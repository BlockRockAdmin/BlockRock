ENTRY(_start)

PHDRS
{
    text PT_LOAD FLAGS(5);
    data PT_LOAD FLAGS(6);
}

SECTIONS
{
    . = 0x00100000;
    .text ALIGN(4096) : {
        KEEP(*(.multiboot))
        *(.text.boot)
        *(.text .text.*)
    } :text
    .rodata ALIGN(16) : { *(.rodata .rodata.*) } :text
    .data ALIGN(4096) : { *(.data .data.*) *(.got .got.*) } :data
    .bss ALIGN(4096) (NOLOAD) : {
        _bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(4096);
        _bss_end = .;
    } :data
    _kernel_end = .;

    /DISCARD/ : { *(.comment .eh_frame .eh_frame_hdr .note .note.*) }
}
