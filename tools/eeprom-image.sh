#!/bin/sh
# Write the EEPROM image of a starfish node: one byte, the 7-bit I2C address.
#
#   tools/eeprom-image.sh 0x20            writes eeprom/node-0x20.hex and .bin
#   tools/eeprom-image.sh 0x21 some/dir   same, into some/dir
#
# Flash it with:  avrdude -p t85 -c avrispmkII -U eeprom:w:eeprom/node-0x20.hex:i
# (needs no tools besides sh and printf)

set -eu

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
    echo "usage: $0 ADDRESS [OUTPUT_DIR]   (ADDRESS 0x08..0x77, e.g. 0x20)" >&2
    exit 1
fi

value=$(( $1 ))
if [ "$value" -lt 8 ] || [ "$value" -gt 119 ]; then
    echo "address $1 is outside 0x08..0x77 (the node would stay silent)" >&2
    exit 1
fi

dir=${2:-eeprom}
mkdir -p "$dir"
name=$(printf 'node-0x%02x' "$value")

# Intel HEX: one data record, 1 byte at address 0, then the end record
checksum=$(( (256 - ((1 + 0 + 0 + 0 + value) % 256)) % 256 ))
printf ':01000000%02X%02X\n:00000001FF\n' "$value" "$checksum" > "$dir/$name.hex"

# raw binary (for avrdude -U eeprom:w:file.bin:r)
printf "$(printf '\\%03o' "$value")" > "$dir/$name.bin"

echo "wrote $dir/$name.hex and $dir/$name.bin (address $(printf '0x%02x' "$value"))"
