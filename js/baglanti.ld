/* JavaScript motoru: kullanıcı alanının başına; kod, sabitler ve veri ayrı sayfalarda (W^X) */
ENTRY(_start)
PHDRS { kod PT_LOAD FLAGS(5); sabit PT_LOAD FLAGS(4); veri PT_LOAD FLAGS(6); }
SECTIONS {
    . = 0xFFFFFFFF80000000;
    .text : { *(.text .text.*) } :kod
    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) } :sabit
    . = ALIGN(4096);
    .data : { *(.data .data.*) } :veri
    .bss : { *(.bss .bss.*) *(COMMON) } :veri
    /DISCARD/ : { *(.eh_frame) *(.note*) *(.comment) }
}
