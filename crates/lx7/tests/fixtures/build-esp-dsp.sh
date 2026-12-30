#!/usr/bin/env bash
# Rebuilds esp-dsp.elf, the image tests/calibration.rs times:
#   build-esp-dsp.sh <esp-dsp checkout> <xtensa-esp-elf bin dir>
# esp-dsp is Apache-2.0, (c) Espressif Systems.
set -euo pipefail
dsp=$(cd "$1" && pwd) bin=$2 out=$(cd "$(dirname "$0")" && pwd)/esp-dsp.elf
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT; cd "$work"
printf '#pragma once\n#define CONFIG_IDF_TARGET_ESP32S3 1\n' > sdkconfig.h
printf '#pragma once\ntypedef int esp_err_t;\n#define ESP_OK 0\n' > esp_err.h
printf '#pragma once\n#define ESP_LOGE(...)\n#define ESP_LOGI(...)\n#define ESP_LOGW(...)\n#define ESP_LOGD(...)\n' > esp_log.h
printf '#pragma once\n#define ESP_IDF_VERSION 1\n#define ESP_IDF_VERSION_VAL(a,b,c) 0\n' > esp_idf_version.h
mkdir -p xtensa/config && : > xtensa/config/core-matmap.h
printf '#pragma once\n#define XCHAL_HAVE_FP 1\n#define XCHAL_HAVE_LOOPS 1\n#define XCHAL_HAVE_MAC16 1\n' > xtensa/config/core-isa.h
cat > link.ld <<'L'
ENTRY(dsps_dotprod_f32_ansi)
SECTIONS {
  .text 0x40371000 : { *(.literal*) *(.text*) }
  .data 0x3fc88000 : { *(.rodata*) *(.data*) *(.bss*) *(COMMON) }
  /DISCARD/ : { *(.xtensa.info) *(.comment) *(.eh_frame) *(.xt.*) }
}
L
inc=(-I. "-I$dsp/modules/dotprod/float"); while read -r d; do inc+=("-I$d"); done < <(find "$dsp/modules" -type d -name include)
src=(); for f in dsps_dotprod_f32_ae32.S dsps_biquad_f32_ae32.S dspm_mult_3x3x3_f32_ae32.S \
  dspm_mult_f32_ae32.S dsps_dotprod_f32_ansi.c dsps_dotprod_s16_ansi.c dsps_biquad_f32_ansi.c \
  dspm_mult_f32_ansi.c; do
  src+=("$(find "$dsp/modules" -name "$f")"); done
"$bin/xtensa-esp32s3-elf-gcc" -O2 -mlongcalls -nostdlib -ffreestanding -w "${inc[@]}" -T link.ld "${src[@]}" -lgcc -o "$out"
"$bin/xtensa-esp32s3-elf-strip" --strip-debug "$out"
