#!/bin/sh
# Rebuilds bootloader.bin and partitions.bin, which are checked in. Needs
# Docker. Only for changes to sdkconfig.defaults or partitions.csv.
set -eu
cd "$(dirname "$0")"
tar -cf - --exclude '*.bin' . | docker run --rm -i --entrypoint bash espressif/idf:v5.5.1 -c '
  . "$IDF_PATH/export.sh" >&2 &&
  mkdir /tmp/b && cd /tmp/b && tar -xf - &&
  idf.py bootloader partition-table >&2 &&
  cp build/bootloader/bootloader.bin build/partition_table/partition-table.bin . &&
  mv partition-table.bin partitions.bin && tar -cf - bootloader.bin partitions.bin' > built.tar
tar -xf built.tar && rm built.tar
