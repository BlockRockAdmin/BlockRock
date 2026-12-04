#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;
use core::{ptr, slice};

use blockrock_verifier::{verify, Outcome, ReplayWorkspace, TrustedProfile};

const MULTIBOOT_MAGIC: u32 = 0x2bad_b002;
const KERNEL_START: u32 = 0x0010_0000;
const COM1: u16 = 0x3f8;

unsafe extern "C" {
    static _kernel_end: u8;
}

#[repr(C)]
struct MultibootInfo {
    flags: u32,
    mem_lower: u32,
    mem_upper: u32,
    boot_device: u32,
    cmdline: u32,
    mods_count: u32,
    mods_addr: u32,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Module {
    start: u32,
    end: u32,
    cmdline: u32,
    reserved: u32,
}

impl MultibootInfo {
    fn in_ram(&self, start: u32, end: u32) -> bool {
        let lower_end = u64::from(self.mem_lower) * 1024;
        let upper_end = u64::from(KERNEL_START) + u64::from(self.mem_upper) * 1024;
        start >= 0x1000
            && start <= end
            && (u64::from(end) <= lower_end
                || (start >= KERNEL_START && u64::from(end) <= upper_end))
    }
}

impl Module {
    fn overlaps(self, start: u32, end: u32) -> bool {
        self.start < self.end && start < end && self.start < end && start < self.end
    }

    fn valid(self, info: &MultibootInfo) -> bool {
        let kernel_end = ptr::addr_of!(_kernel_end) as u32;
        info.in_ram(self.start, self.end) && !self.overlaps(KERNEL_START, kernel_end)
    }

    /// The caller has checked this range against loader-provided RAM bounds and the kernel.
    unsafe fn bytes(self) -> &'static [u8] {
        if self.start == self.end {
            return &[];
        }
        // Multiboot modules are read-only for the lifetime of the verifier.
        unsafe { slice::from_raw_parts(self.start as *const u8, (self.end - self.start) as usize) }
    }
}

fn modules(magic: u32, address: u32) -> Option<(&'static [u8], &'static [u8])> {
    if magic != MULTIBOOT_MAGIC || address < 0x1000 {
        return None;
    }
    let info_end = address.checked_add(size_of::<MultibootInfo>() as u32)?;
    // The bootloader supplies an initialized information block in the identity map.
    let info = unsafe { ptr::read_unaligned(address as *const MultibootInfo) };
    let required_flags = (1 << 0) | (1 << 3);
    if info.flags & required_flags != required_flags
        || info.mods_count != 2
        || !info.in_ram(address, info_end)
    {
        return None;
    }

    let table_end = info
        .mods_addr
        .checked_add(size_of::<[Module; 2]>() as u32)?;
    if !info.in_ram(info.mods_addr, table_end) {
        return None;
    }
    // The loader provided two complete descriptors in the checked RAM range.
    let [export, profile] = unsafe { ptr::read_unaligned(info.mods_addr as *const [Module; 2]) };
    if !export.valid(&info) || !profile.valid(&info) || export.overlaps(profile.start, profile.end)
    {
        return None;
    }
    Some(unsafe { (export.bytes(), profile.bytes()) })
}

fn outb(port: u16, value: u8) {
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags))
    }
}

fn inb(port: u16) -> u8 {
    let value;
    unsafe {
        asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags))
    }
    value
}

fn init_serial() {
    outb(COM1 + 3, 0x03);
    outb(COM1 + 1, 0x00);
    outb(COM1 + 3, 0x80);
    outb(COM1, 0x01); // divisor 1, 115200 baud
    outb(COM1 + 1, 0x00);
    outb(COM1 + 3, 0x03); // 8N1
    outb(COM1 + 2, 0x07); // enable and clear FIFOs
    outb(COM1 + 4, 0x03); // DTR and RTS
}

fn serial(bytes: &[u8]) {
    for &byte in bytes {
        while inb(COM1 + 5) & 0x20 == 0 {
            core::hint::spin_loop();
        }
        outb(COM1, byte);
    }
}

fn decimal(mut value: u64) {
    let mut buffer = [0; 20];
    for digit in buffer.iter_mut().rev() {
        *digit = b'0' + (value % 10) as u8;
        value /= 10;
    }
    let start = buffer.iter().position(|&byte| byte != b'0').unwrap_or(19);
    serial(&buffer[start..]);
}

fn tsc() -> u64 {
    let (low, high): (u32, u32);
    // Keep both the CPU and compiler from moving verification across the timestamp.
    unsafe {
        asm!(
            "lfence", "rdtsc", "lfence",
            out("eax") low, out("edx") high,
            options(nostack, preserves_flags)
        );
    }
    (u64::from(high) << 32) | u64::from(low)
}

fn finish(code: &str, index: Option<u32>, blocks: u32, ticks: u64, success: bool) -> ! {
    serial(b"BRAU_RESULT ");
    serial(code.as_bytes());
    serial(b" ");
    match index {
        Some(index) => decimal(u64::from(index)),
        None => serial(b"-"),
    }
    serial(b" blocks=");
    decimal(u64::from(blocks));
    serial(b" tsc=");
    decimal(ticks);
    serial(b"\r\n");

    while inb(COM1 + 5) & 0x40 == 0 {
        core::hint::spin_loop();
    }
    let exit: u32 = if success { 0x10 } else { 0x11 };
    unsafe {
        asm!("out dx, eax", in("dx") 0xf4_u16, in("eax") exit, options(nostack, preserves_flags));
        // QEMU's ACPI PM1 control port provides shutdown without isa-debug-exit.
        asm!("out dx, ax", in("dx") 0x604_u16, in("ax") 0x2000_u16, options(nostack, preserves_flags));
    }
    loop {
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

#[no_mangle]
extern "C" fn rust_main(magic: u32, info: u32) -> ! {
    init_serial();
    let Some((bytes, profile)) = modules(magic, info) else {
        finish("boot", None, 0, 0, false);
    };
    let Ok(profile) = TrustedProfile::from_brpf(profile) else {
        finish("profile", None, 0, 0, false);
    };
    let start = tsc();
    static mut WORKSPACE: ReplayWorkspace = ReplayWorkspace::new();
    // This single-core boot path calls rust_main once. No other code accesses
    // the workspace, and the loader ranges exclude all kernel memory.
    let result = verify(bytes, &profile, unsafe {
        &mut *ptr::addr_of_mut!(WORKSPACE)
    });
    let elapsed = tsc().wrapping_sub(start);
    finish(
        result.outcome.as_str(),
        result.block_index,
        result.blocks,
        elapsed,
        result.outcome == Outcome::Ok,
    );
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    finish("panic", None, 0, 0, false);
}
