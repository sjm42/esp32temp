# Repository Guidelines

## Structure

`src/*.rs` is plain Rust without hardware dependencies and holds the host tests. `src/device/` is everything that needs the
chip. `web/` is the web page, gzip-compressed into the firmware by `build.rs`. The README has a table of all files.

- Pins of each board are only in `src/device/board.rs`. ESP32-C3 and ESP32 are told apart by `target_arch`; there are no
  Cargo features.
- MQTT topics and Home Assistant entities follow a sensor's name (`NamedSensor::key`), so that another sensor can take its
  place. Without a name they follow its ID (`src/sensor.rs`), whose written form must not change, as it is also in the
  settings. For unnamed wired sensors they are those of version 2.
- The internal pull-up of the 1-Wire pins stays on (`src/device/onewire.rs`), which the wrapper in esp-idf-hal cannot do.
- RAM is the tight limit, not flash. See the comments in `sdkconfig.defaults` before changing it.

## Commands

- `./test`: host tests
- `./build_board c3`, `./build_board wroom32`: firmware build
- `cargo clippy --release`: lint for the ESP32-C3. Clippy denies panic, unwrap and expect
- `cargo fmt`
- `./flash c3`, `./make_ota_image c3`: see the README
- `python3 -B -m unittest discover -s tests -p 'test_*.py'`: test of the image size check

Run the host tests, clippy and both firmware builds before a commit that changes code.

## Dependencies

Use the latest published versions, except `libc`: see the comment in `Cargo.toml`. After changing ESP-IDF components, delete
`components_esp32*.lock` and touch `sdkconfig.defaults`.

## Commits

Short, imperative subjects. Add a body when runtime behaviour, defaults or flashing change. For behaviour that only hardware
can show, say what was tested on which board, and what was not.

## Changelog

Changes that users notice go under Unreleased in `CHANGELOG.md`, in the same commit, or with their hash if added later. A release
moves them under its version and date.
