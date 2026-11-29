; Derivato da llm.asm 02-baremetal-os/boot.asm, commit 9389c88, MIT.
; Copyright (c) 2026 Alexey Fateev (alesha-pro). See LICENSE.llm.asm.
;
; Multiboot 1 enters in 32-bit protected mode. Preserve the loader registers,
; map the 32-bit address space for its physical pointers, and enter Rust in
; long mode using the System V x86-64 calling convention.

extern _bss_start, _bss_end, rust_main
global _start

section .multiboot alloc align=4
    %define MB_MAGIC 0x1badb002
    %define MB_FLAGS 0x03            ; aligned modules and memory information
    dd MB_MAGIC, MB_FLAGS, -(MB_MAGIC + MB_FLAGS)

section .text.boot
bits 32
default abs
_start:
    cli
    cld
    mov     esi, eax                 ; Multiboot magic
    mov     ebp, ebx                 ; Multiboot information pointer

    mov     edi, _bss_start
    mov     ecx, _bss_end
    sub     ecx, edi
    shr     ecx, 2
    xor     eax, eax
    rep     stosd

    mov     eax, pdpt_table
    or      eax, 0x03
    mov     [pml4_table], eax

    mov     edi, pdpt_table
    mov     eax, pd_tables
    or      eax, 0x03
    mov     ecx, 4
.fill_pdpt:
    mov     [edi], eax
    add     edi, 8
    add     eax, 4096
    loop    .fill_pdpt

    mov     edi, pd_tables
    mov     eax, 0x83                ; present, writable, 2 MiB page
    mov     ecx, 4 * 512
.fill_pd:
    mov     [edi], eax
    add     edi, 8
    add     eax, 0x00200000
    loop    .fill_pd

    mov     eax, pml4_table
    mov     cr3, eax
    mov     eax, cr4
    or      eax, (1 << 5) | (1 << 9) | (1 << 10) ; PAE and SSE state
    mov     cr4, eax

    mov     ecx, 0xc0000080          ; IA32_EFER
    rdmsr
    or      eax, (1 << 8)            ; LME
    wrmsr

    mov     eax, cr0
    and     eax, ~((1 << 2) | (1 << 3)) ; clear EM and TS
    or      eax, (1 << 31) | (1 << 1) | 1 ; PG, MP and PE
    mov     cr0, eax

    lgdt    [gdt64_ptr]
    jmp     0x08:long_mode_start

bits 64
default rel
long_mode_start:
    mov     ax, 0x10
    mov     ds, ax
    mov     es, ax
    mov     ss, ax
    mov     fs, ax
    mov     gs, ax

    lea     rsp, [stack_top]
    fninit
    ldmxcsr [mxcsr_default]
    mov     edi, esi
    mov     esi, ebp
    xor     ebp, ebp
    call    rust_main
.halt:
    hlt
    jmp     .halt

section .rodata align=8
gdt64:
    dq 0
    dq 0x00af9a000000ffff           ; long mode code
    dq 0x00cf92000000ffff           ; data
gdt64_ptr:
    dw $ - gdt64 - 1
    dd gdt64
align 4
mxcsr_default:
    dd 0x1f80

section .bss align=4096
pml4_table: resb 4096
pdpt_table: resb 4096
pd_tables:  resb 4 * 4096
alignb 16
stack:      resb 64 * 1024
stack_top:

section .note.GNU-stack noalloc noexec nowrite progbits
