/* Lays the image out as ESP-IDF would, so caches see realistic addresses. */
ENTRY(knob_frame)
/* What `sim` calls. */
EXTERN(knob_start knob_render knob_buffer knob_turn knob_down knob_move knob_up knob_front knob_view knob_cups)
MEMORY {
  iram (rwx) : ORIGIN = 0x40374000, LENGTH = 64K
  dram (rw)  : ORIGIN = 0x3fc88000, LENGTH = 320K
  irom (rx)  : ORIGIN = 0x42000020, LENGTH = 2M - 0x20
  drom (r)   : ORIGIN = 0x3c200020, LENGTH = 4M - 0x20
}
SECTIONS {
  .iram  : ALIGN(16) { *(.iram1.literal .iram1.*.literal .literal.iram1.*) *(.iram1 .iram1.*) } > iram
  .text  : ALIGN(16) { *(.literal .literal.* .text .text.*) } > irom
  .rodata : ALIGN(64) { *(.rodata .rodata.*) } > drom
  .data  : ALIGN(64) { *(.data .data.*) } > dram
  .bss   : ALIGN(64) { *(.bss .bss.* COMMON) } > dram
  /DISCARD/ : { *(.eh_frame .eh_frame.*) }
}
