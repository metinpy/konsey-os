ENTRY(_start)

SECTIONS
{
    . = 0xFFFFFFFF80100000;

    .text : { *(.text .text.*) }
    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) }
    . = ALIGN(4096);
    .data : { *(.data .data.*) }
    . = ALIGN(4096);
    .bss : { *(.bss .bss.*) *(COMMON) }
    . = ALIGN(4096);

    /DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) }
}
