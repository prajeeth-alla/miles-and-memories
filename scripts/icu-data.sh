#!/usr/bin/env bash
# Prints a directory with ICU's data without the dictionary of Chinese and
# Japanese words, which takes 2 MB of the app. Give it to cargo as
# ICU4X_DATA_DIR.
#
# The dictionary only finds whole words, as a double tap selects them. Without it
# Chinese and Japanese text still breaks into lines, by rule. The dictionaries of
# Thai, Lao, Khmer and Burmese stay: their lines can't be broken without.
set -euo pipefail
cd "$(dirname "$0")/.."

# Cargo's variable is for all of ICU's crates, so the directory has the data of
# each. Its name has their versions: an update makes a new one.
crates=()
while IFS= read -r manifest; do crates+=("$(dirname "$manifest")"); done < <(
    cargo metadata --locked --format-version 1 |
        grep -oE '"manifest_path":"[^"]*/icu_[a-z_]+_data-[^"]*"' | cut -d'"' -f4 | sort -u
)
names="$(basename -a "${crates[@]}")"
output="$PWD/target/icu/$(cksum <<<"$names" | cut -d' ' -f1)"

if [[ ! -f "$output/mod.rs" ]]; then
    rm -rf "$output" "$output.new"
    mkdir -p "$output.new"
    for crate in "${crates[@]}"; do cp "$crate"/data/*.rs.data "$output.new"; done
    # An empty table that no request finds anything in, which ICU allows for.
    perl -0pi -e '
        s/store : b"und\\x1Ecjdict\\x80"/store : b""/ or die "the dictionary has a new format";
        s/(const VALUES : [^=]*=) & \[.*\] ;/$1 & [] ;/s or die "the dictionary has a new format";
    ' "$output.new/segmenter_dictionary_auto_v2.rs.data"
    {
        for file in "$output.new"/*.rs.data; do echo "include!(\"$(basename "$file")\");"; done
        # What follows the includes is the same in each crate.
        grep -hv '^include!' "${crates[0]}/data/mod.rs" | sed '/^pub use __make_provider/q'
    } >"$output.new/mod.rs"
    mv "$output.new" "$output"
fi
echo "$output"
