# Third-Party Open Source Licenses

This inventory is generated **offline** from `cargo metadata --format-version=1 --offline` and `android/gradle/libs.versions.toml` with zero network requests.
It is provided for distribution transparency and compliance review, and is not a legal opinion or a change to Holm's own **MIT License** (`LICENSE`).

## Key Copyleft & Special-Notice Components

| Component | Version | License | Notes |
| --- | --- | --- | --- |
| **UniFFI family** (`uniffi`, `uniffi_bindgen`, `uniffi_core`, `uniffi_internal_macros`, `uniffi_macros`, `uniffi_meta`, `uniffi_pipeline`, `uniffi_udl`) | `0.29.5` | `MPL-2.0` | Upstream crate archives omit the `LICENSE` file. Preserve the exact upstream MPL-2.0 text at `packaging/licenses/UniFFI-MPL-2.0.txt` before public binary releases (source: https://github.com/mozilla/uniffi-rs/tree/v0.29.5). |
| **libsqlite3-sys** (bundled SQLite) | `0.30.1` | `MIT` (wrapper) + SQLite Public Domain | See https://sqlite.org/copyright.html for bundled SQLite provenance and dedication statement. |
| **unicode-ident** | resolved below | `(MIT OR Apache-2.0) AND Unicode-3.0` | Preserve Unicode-3.0 terms alongside the selected code license. |
| **com.google.zxing:core** (Android QR) | `3.5.3` | `Apache-2.0` | Pure open-source QR encoding/decoding; zero Google Play Services. |
| **net.java.dev.jna:jna** (Android UniFFI runtime) | `5.16.0` | `Apache-2.0 OR LGPL-2.1-or-later` | Ship under the permitted Apache-2.0 option. |

## Apple (SwiftPM)

The Swift package (`apple/Package.swift`) has **zero external Swift package dependencies**. It links only against Apple system frameworks and the locally built `HolmCore.xcframework` derived from the Rust workspace below.

## Android Dependencies (`android/gradle/libs.versions.toml`)

| Alias | Coordinates | Version | License | Upstream |
| --- | --- | --- | --- | --- |
| `androidx-core-ktx` | `androidx.core:core-ktx` | `1.15.0` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/core |
| `androidx-lifecycle-runtime-ktx` | `androidx.lifecycle:lifecycle-runtime-ktx` | `2.8.7` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/lifecycle |
| `androidx-lifecycle-viewmodel-compose` | `androidx.lifecycle:lifecycle-viewmodel-compose` | `2.8.7` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/lifecycle |
| `androidx-activity-compose` | `androidx.activity:activity-compose` | `1.10.1` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/activity |
| `androidx-compose-bom` | `androidx.compose:compose-bom` | `2025.04.01` | `Apache-2.0` | https://developer.android.com/jetpack/compose/bom |
| `androidx-ui` | `androidx.compose.ui:ui` | `BOM-managed` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/compose-ui |
| `androidx-ui-graphics` | `androidx.compose.ui:ui-graphics` | `BOM-managed` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/compose-ui |
| `androidx-ui-tooling` | `androidx.compose.ui:ui-tooling` | `BOM-managed` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/compose-ui |
| `androidx-ui-tooling-preview` | `androidx.compose.ui:ui-tooling-preview` | `BOM-managed` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/compose-ui |
| `androidx-material3` | `androidx.compose.material3:material3` | `BOM-managed` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/compose-material3 |
| `androidx-material-icons-extended` | `androidx.compose.material:material-icons-extended` | `BOM-managed` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/compose-material |
| `androidx-navigation-compose` | `androidx.navigation:navigation-compose` | `2.8.9` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/navigation |
| `kotlinx-coroutines-android` | `org.jetbrains.kotlinx:kotlinx-coroutines-android` | `1.9.0` | `Apache-2.0` | https://github.com/Kotlin/kotlinx.coroutines |
| `kotlinx-coroutines-test` | `org.jetbrains.kotlinx:kotlinx-coroutines-test` | `1.9.0` | `Apache-2.0` | https://github.com/Kotlin/kotlinx.coroutines |
| `okhttp` | `com.squareup.okhttp3:okhttp` | `4.12.0` | `Apache-2.0` | https://github.com/square/okhttp |
| `androidx-work-runtime-ktx` | `androidx.work:work-runtime-ktx` | `2.10.0` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/work |
| `androidx-security-crypto` | `androidx.security:security-crypto` | `1.1.0-alpha06` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/security |
| `androidx-camera-core` | `androidx.camera:camera-core` | `1.4.2` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/camera |
| `androidx-camera-camera2` | `androidx.camera:camera-camera2` | `1.4.2` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/camera |
| `androidx-camera-lifecycle` | `androidx.camera:camera-lifecycle` | `1.4.2` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/camera |
| `androidx-camera-view` | `androidx.camera:camera-view` | `1.4.2` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/camera |
| `zxing-core` | `com.google.zxing:core` | `3.5.3` | `Apache-2.0` | https://github.com/zxing/zxing |
| `jna` | `net.java.dev.jna:jna` | `5.16.0` | `Apache-2.0 OR LGPL-2.1-or-later` | https://github.com/java-native-access/jna |
| `junit` | `junit:junit` | `4.13.2` | `EPL-1.0` | https://github.com/junit-team/junit4 |
| `org-json` | `org.json:json` | `20240303` | `JSON (MIT-like permissive)` | https://github.com/stleary/JSON-java |

## Rust Cargo Dependency Summary (Offline Graph)

Total resolved third-party crates (including build and target-specific dependencies): **181**.

| SPDX License Expression | Crate Count |
| --- | --- |
| `MIT OR Apache-2.0` | 106 |
| `MIT` | 21 |
| `Apache-2.0 OR MIT` | 14 |
| `MIT/Apache-2.0` | 11 |
| `MPL-2.0` | 8 |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 5 |
| `CC0-1.0` | 3 |
| `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | 2 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 2 |
| `BSD-2-Clause OR Apache-2.0 OR MIT` | 2 |
| `0BSD OR MIT OR Apache-2.0` | 1 |
| `Unlicense OR MIT` | 1 |
| `MIT OR Zlib OR Apache-2.0` | 1 |
| `Apache-2.0` | 1 |
| `BSD-3-Clause` | 1 |
| `Zlib OR Apache-2.0 OR MIT` | 1 |
| `CDLA-Permissive-2.0` | 1 |

## Full Rust Cargo Dependency Inventory

| Crate | Version | License | Source |
| --- | --- | --- | --- |
| `adler2` | `2.0.1` | `0BSD OR MIT OR Apache-2.0` | https://crates.io/crates/adler2/2.0.1 |
| `aead` | `0.5.2` | `MIT OR Apache-2.0` | https://crates.io/crates/aead/0.5.2 |
| `ahash` | `0.8.17` | `MIT OR Apache-2.0` | https://crates.io/crates/ahash/0.8.17 |
| `android_system_properties` | `0.1.7` | `MIT OR Apache-2.0` | https://crates.io/crates/android_system_properties/0.1.7 |
| `anstyle` | `1.0.15` | `MIT OR Apache-2.0` | https://crates.io/crates/anstyle/1.0.15 |
| `anyhow` | `1.0.105` | `MIT OR Apache-2.0` | https://crates.io/crates/anyhow/1.0.105 |
| `arrayvec` | `0.7.9` | `MIT OR Apache-2.0` | https://crates.io/crates/arrayvec/0.7.9 |
| `askama` | `0.13.1` | `MIT OR Apache-2.0` | https://crates.io/crates/askama/0.13.1 |
| `askama_derive` | `0.13.1` | `MIT OR Apache-2.0` | https://crates.io/crates/askama_derive/0.13.1 |
| `askama_parser` | `0.13.0` | `MIT OR Apache-2.0` | https://crates.io/crates/askama_parser/0.13.0 |
| `autocfg` | `1.5.2` | `Apache-2.0 OR MIT` | https://crates.io/crates/autocfg/1.5.2 |
| `base64` | `0.23.1` | `MIT OR Apache-2.0` | https://crates.io/crates/base64/0.23.1 |
| `base64ct` | `1.8.3` | `Apache-2.0 OR MIT` | https://crates.io/crates/base64ct/1.8.3 |
| `basic-toml` | `0.1.10` | `MIT OR Apache-2.0` | https://crates.io/crates/basic-toml/0.1.10 |
| `bip39` | `2.2.2` | `CC0-1.0` | https://crates.io/crates/bip39/2.2.2 |
| `bitcoin_hashes` | `0.14.101` | `CC0-1.0` | https://crates.io/crates/bitcoin_hashes/0.14.101 |
| `bitflags` | `2.13.2` | `MIT OR Apache-2.0` | https://crates.io/crates/bitflags/2.13.2 |
| `block-buffer` | `0.10.4` | `MIT OR Apache-2.0` | https://crates.io/crates/block-buffer/0.10.4 |
| `bumpalo` | `3.20.4` | `MIT OR Apache-2.0` | https://crates.io/crates/bumpalo/3.20.4 |
| `bytes` | `1.12.2` | `MIT` | https://crates.io/crates/bytes/1.12.2 |
| `camino` | `1.2.6` | `MIT OR Apache-2.0` | https://crates.io/crates/camino/1.2.6 |
| `cargo-platform` | `0.1.9` | `MIT OR Apache-2.0` | https://crates.io/crates/cargo-platform/0.1.9 |
| `cargo_metadata` | `0.19.2` | `MIT` | https://crates.io/crates/cargo_metadata/0.19.2 |
| `cc` | `1.15.0` | `MIT OR Apache-2.0` | https://crates.io/crates/cc/1.15.0 |
| `cfg-if` | `1.0.5` | `MIT OR Apache-2.0` | https://crates.io/crates/cfg-if/1.0.5 |
| `chacha20` | `0.9.1` | `Apache-2.0 OR MIT` | https://crates.io/crates/chacha20/0.9.1 |
| `chacha20poly1305` | `0.10.1` | `Apache-2.0 OR MIT` | https://crates.io/crates/chacha20poly1305/0.10.1 |
| `chrono` | `0.4.46` | `MIT OR Apache-2.0` | https://crates.io/crates/chrono/0.4.46 |
| `cipher` | `0.4.4` | `MIT OR Apache-2.0` | https://crates.io/crates/cipher/0.4.4 |
| `clap` | `4.6.10` | `MIT OR Apache-2.0` | https://crates.io/crates/clap/4.6.10 |
| `clap_builder` | `4.6.10` | `MIT OR Apache-2.0` | https://crates.io/crates/clap_builder/4.6.10 |
| `clap_derive` | `4.6.9` | `MIT OR Apache-2.0` | https://crates.io/crates/clap_derive/4.6.9 |
| `clap_lex` | `1.1.2` | `MIT OR Apache-2.0` | https://crates.io/crates/clap_lex/1.1.2 |
| `core-foundation` | `0.10.1` | `MIT OR Apache-2.0` | https://crates.io/crates/core-foundation/0.10.1 |
| `core-foundation-sys` | `0.8.7` | `MIT OR Apache-2.0` | https://crates.io/crates/core-foundation-sys/0.8.7 |
| `cpufeatures` | `0.2.17` | `MIT OR Apache-2.0` | https://crates.io/crates/cpufeatures/0.2.17 |
| `crc32fast` | `1.5.6` | `MIT OR Apache-2.0` | https://crates.io/crates/crc32fast/1.5.6 |
| `crypto-common` | `0.1.7` | `MIT OR Apache-2.0` | https://crates.io/crates/crypto-common/0.1.7 |
| `data-encoding` | `2.11.1` | `MIT` | https://crates.io/crates/data-encoding/2.11.1 |
| `der` | `0.8.3` | `Apache-2.0 OR MIT` | https://crates.io/crates/der/0.8.3 |
| `digest` | `0.10.7` | `MIT OR Apache-2.0` | https://crates.io/crates/digest/0.10.7 |
| `equivalent` | `1.0.3` | `Apache-2.0 OR MIT` | https://crates.io/crates/equivalent/1.0.3 |
| `errno` | `0.3.15` | `MIT OR Apache-2.0` | https://crates.io/crates/errno/0.3.15 |
| `fallible-iterator` | `0.3.0` | `MIT/Apache-2.0` | https://crates.io/crates/fallible-iterator/0.3.0 |
| `fallible-streaming-iterator` | `0.1.9` | `MIT/Apache-2.0` | https://crates.io/crates/fallible-streaming-iterator/0.1.9 |
| `fastrand` | `2.5.0` | `Apache-2.0 OR MIT` | https://crates.io/crates/fastrand/2.5.0 |
| `find-msvc-tools` | `0.1.18` | `MIT OR Apache-2.0` | https://crates.io/crates/find-msvc-tools/0.1.18 |
| `flate2` | `1.1.11` | `MIT OR Apache-2.0` | https://crates.io/crates/flate2/1.1.11 |
| `foreign-types` | `0.3.2` | `MIT/Apache-2.0` | https://crates.io/crates/foreign-types/0.3.2 |
| `foreign-types-shared` | `0.1.1` | `MIT/Apache-2.0` | https://crates.io/crates/foreign-types-shared/0.1.1 |
| `fs-err` | `2.11.0` | `MIT/Apache-2.0` | https://crates.io/crates/fs-err/2.11.0 |
| `futures-core` | `0.3.34` | `MIT OR Apache-2.0` | https://crates.io/crates/futures-core/0.3.34 |
| `futures-task` | `0.3.34` | `MIT OR Apache-2.0` | https://crates.io/crates/futures-task/0.3.34 |
| `futures-util` | `0.3.34` | `MIT OR Apache-2.0` | https://crates.io/crates/futures-util/0.3.34 |
| `generic-array` | `0.14.7` | `MIT` | https://crates.io/crates/generic-array/0.14.7 |
| `getrandom` | `0.2.17` | `MIT OR Apache-2.0` | https://crates.io/crates/getrandom/0.2.17 |
| `getrandom` | `0.3.4` | `MIT OR Apache-2.0` | https://crates.io/crates/getrandom/0.3.4 |
| `getrandom` | `0.4.4` | `MIT OR Apache-2.0` | https://crates.io/crates/getrandom/0.4.4 |
| `glob` | `0.3.4` | `MIT OR Apache-2.0` | https://crates.io/crates/glob/0.3.4 |
| `goblin` | `0.8.2` | `MIT` | https://crates.io/crates/goblin/0.8.2 |
| `hashbrown` | `0.14.5` | `MIT OR Apache-2.0` | https://crates.io/crates/hashbrown/0.14.5 |
| `hashbrown` | `0.17.2` | `MIT OR Apache-2.0` | https://crates.io/crates/hashbrown/0.17.2 |
| `hashlink` | `0.9.1` | `MIT OR Apache-2.0` | https://crates.io/crates/hashlink/0.9.1 |
| `heck` | `0.5.0` | `MIT OR Apache-2.0` | https://crates.io/crates/heck/0.5.0 |
| `hex-conservative` | `0.2.3` | `CC0-1.0` | https://crates.io/crates/hex-conservative/0.2.3 |
| `hkdf` | `0.12.4` | `MIT OR Apache-2.0` | https://crates.io/crates/hkdf/0.12.4 |
| `hmac` | `0.12.1` | `MIT OR Apache-2.0` | https://crates.io/crates/hmac/0.12.1 |
| `http` | `1.6.0` | `MIT OR Apache-2.0` | https://crates.io/crates/http/1.6.0 |
| `httparse` | `1.10.1` | `MIT OR Apache-2.0` | https://crates.io/crates/httparse/1.10.1 |
| `iana-time-zone` | `0.1.65` | `MIT OR Apache-2.0` | https://crates.io/crates/iana-time-zone/0.1.65 |
| `iana-time-zone-haiku` | `0.1.2` | `MIT OR Apache-2.0` | https://crates.io/crates/iana-time-zone-haiku/0.1.2 |
| `indexmap` | `2.15.0` | `Apache-2.0 OR MIT` | https://crates.io/crates/indexmap/2.15.0 |
| `inout` | `0.1.4` | `MIT OR Apache-2.0` | https://crates.io/crates/inout/0.1.4 |
| `itoa` | `1.0.19` | `MIT OR Apache-2.0` | https://crates.io/crates/itoa/1.0.19 |
| `js-sys` | `0.3.107` | `MIT OR Apache-2.0` | https://crates.io/crates/js-sys/0.3.107 |
| `libc` | `0.2.192` | `MIT OR Apache-2.0` | https://crates.io/crates/libc/0.2.192 |
| `libsqlite3-sys` | `0.30.1` | `MIT` | https://crates.io/crates/libsqlite3-sys/0.30.1 |
| `linux-raw-sys` | `0.12.1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://crates.io/crates/linux-raw-sys/0.12.1 |
| `log` | `0.4.35` | `MIT OR Apache-2.0` | https://crates.io/crates/log/0.4.35 |
| `memchr` | `2.8.4` | `Unlicense OR MIT` | https://crates.io/crates/memchr/2.8.4 |
| `minimal-lexical` | `0.2.1` | `MIT/Apache-2.0` | https://crates.io/crates/minimal-lexical/0.2.1 |
| `miniz_oxide` | `0.9.1` | `MIT OR Zlib OR Apache-2.0` | https://crates.io/crates/miniz_oxide/0.9.1 |
| `native-tls` | `0.2.18` | `MIT OR Apache-2.0` | https://crates.io/crates/native-tls/0.2.18 |
| `nom` | `7.1.3` | `MIT` | https://crates.io/crates/nom/7.1.3 |
| `num-traits` | `0.2.19` | `MIT OR Apache-2.0` | https://crates.io/crates/num-traits/0.2.19 |
| `once_cell` | `1.21.4` | `MIT OR Apache-2.0` | https://crates.io/crates/once_cell/1.21.4 |
| `opaque-debug` | `0.3.1` | `MIT OR Apache-2.0` | https://crates.io/crates/opaque-debug/0.3.1 |
| `openssl` | `0.10.83` | `Apache-2.0` | https://crates.io/crates/openssl/0.10.83 |
| `openssl-macros` | `0.1.2` | `MIT OR Apache-2.0` | https://crates.io/crates/openssl-macros/0.1.2 |
| `openssl-probe` | `0.2.2` | `MIT OR Apache-2.0` | https://crates.io/crates/openssl-probe/0.2.2 |
| `openssl-sys` | `0.9.119` | `MIT` | https://crates.io/crates/openssl-sys/0.9.119 |
| `pem-rfc7468` | `1.0.0` | `Apache-2.0 OR MIT` | https://crates.io/crates/pem-rfc7468/1.0.0 |
| `percent-encoding` | `2.3.2` | `MIT OR Apache-2.0` | https://crates.io/crates/percent-encoding/2.3.2 |
| `pin-project-lite` | `0.2.19` | `Apache-2.0 OR MIT` | https://crates.io/crates/pin-project-lite/0.2.19 |
| `pkg-config` | `0.3.34` | `MIT OR Apache-2.0` | https://crates.io/crates/pkg-config/0.3.34 |
| `plain` | `0.2.3` | `MIT/Apache-2.0` | https://crates.io/crates/plain/0.2.3 |
| `poly1305` | `0.8.0` | `Apache-2.0 OR MIT` | https://crates.io/crates/poly1305/0.8.0 |
| `ppv-lite86` | `0.2.21` | `MIT OR Apache-2.0` | https://crates.io/crates/ppv-lite86/0.2.21 |
| `proc-macro2` | `1.0.107` | `MIT OR Apache-2.0` | https://crates.io/crates/proc-macro2/1.0.107 |
| `quote` | `1.0.47` | `MIT OR Apache-2.0` | https://crates.io/crates/quote/1.0.47 |
| `r-efi` | `5.3.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | https://crates.io/crates/r-efi/5.3.0 |
| `r-efi` | `7.2.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | https://crates.io/crates/r-efi/7.2.0 |
| `rand` | `0.9.5` | `MIT OR Apache-2.0` | https://crates.io/crates/rand/0.9.5 |
| `rand_chacha` | `0.9.0` | `MIT OR Apache-2.0` | https://crates.io/crates/rand_chacha/0.9.0 |
| `rand_core` | `0.6.4` | `MIT OR Apache-2.0` | https://crates.io/crates/rand_core/0.6.4 |
| `rand_core` | `0.9.5` | `MIT OR Apache-2.0` | https://crates.io/crates/rand_core/0.9.5 |
| `rusqlite` | `0.32.1` | `MIT` | https://crates.io/crates/rusqlite/0.32.1 |
| `rustc-hash` | `2.1.5` | `Apache-2.0 OR MIT` | https://crates.io/crates/rustc-hash/2.1.5 |
| `rustix` | `1.1.6` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://crates.io/crates/rustix/1.1.6 |
| `rustls-pki-types` | `1.16.0` | `MIT OR Apache-2.0` | https://crates.io/crates/rustls-pki-types/1.16.0 |
| `rustversion` | `1.0.23` | `MIT OR Apache-2.0` | https://crates.io/crates/rustversion/1.0.23 |
| `schannel` | `0.1.31` | `MIT` | https://crates.io/crates/schannel/0.1.31 |
| `scroll` | `0.12.0` | `MIT` | https://crates.io/crates/scroll/0.12.0 |
| `scroll_derive` | `0.12.1` | `MIT` | https://crates.io/crates/scroll_derive/0.12.1 |
| `security-framework` | `3.7.0` | `MIT OR Apache-2.0` | https://crates.io/crates/security-framework/3.7.0 |
| `security-framework-sys` | `2.17.0` | `MIT OR Apache-2.0` | https://crates.io/crates/security-framework-sys/2.17.0 |
| `semver` | `1.0.28` | `MIT OR Apache-2.0` | https://crates.io/crates/semver/1.0.28 |
| `serde` | `1.0.230` | `MIT OR Apache-2.0` | https://crates.io/crates/serde/1.0.230 |
| `serde_core` | `1.0.230` | `MIT OR Apache-2.0` | https://crates.io/crates/serde_core/1.0.230 |
| `serde_derive` | `1.0.230` | `MIT OR Apache-2.0` | https://crates.io/crates/serde_derive/1.0.230 |
| `serde_json` | `1.0.157` | `MIT OR Apache-2.0` | https://crates.io/crates/serde_json/1.0.157 |
| `sha2` | `0.10.9` | `MIT OR Apache-2.0` | https://crates.io/crates/sha2/0.10.9 |
| `shlex` | `2.0.1` | `MIT OR Apache-2.0` | https://crates.io/crates/shlex/2.0.1 |
| `simd-adler32` | `0.3.10` | `MIT` | https://crates.io/crates/simd-adler32/0.3.10 |
| `siphasher` | `0.3.11` | `MIT/Apache-2.0` | https://crates.io/crates/siphasher/0.3.11 |
| `slab` | `0.4.12` | `MIT` | https://crates.io/crates/slab/0.4.12 |
| `smallvec` | `1.16.7` | `MIT OR Apache-2.0` | https://crates.io/crates/smallvec/1.16.7 |
| `smawk` | `0.3.3` | `MIT` | https://crates.io/crates/smawk/0.3.3 |
| `static_assertions` | `1.1.0` | `MIT OR Apache-2.0` | https://crates.io/crates/static_assertions/1.1.0 |
| `strsim` | `0.11.1` | `MIT` | https://crates.io/crates/strsim/0.11.1 |
| `subtle` | `2.6.1` | `BSD-3-Clause` | https://crates.io/crates/subtle/2.6.1 |
| `syn` | `2.0.119` | `MIT OR Apache-2.0` | https://crates.io/crates/syn/2.0.119 |
| `syn` | `3.0.10` | `MIT OR Apache-2.0` | https://crates.io/crates/syn/3.0.10 |
| `tempfile` | `3.27.0` | `MIT OR Apache-2.0` | https://crates.io/crates/tempfile/3.27.0 |
| `textwrap` | `0.16.4` | `MIT` | https://crates.io/crates/textwrap/0.16.4 |
| `thiserror` | `2.0.21` | `MIT OR Apache-2.0` | https://crates.io/crates/thiserror/2.0.21 |
| `thiserror-impl` | `2.0.21` | `MIT OR Apache-2.0` | https://crates.io/crates/thiserror-impl/2.0.21 |
| `tinyvec` | `1.13.3` | `Zlib OR Apache-2.0 OR MIT` | https://crates.io/crates/tinyvec/1.13.3 |
| `toml` | `0.5.11` | `MIT/Apache-2.0` | https://crates.io/crates/toml/0.5.11 |
| `typenum` | `1.20.1` | `MIT OR Apache-2.0` | https://crates.io/crates/typenum/1.20.1 |
| `ulid` | `1.2.1` | `MIT` | https://crates.io/crates/ulid/1.2.1 |
| `unicode-ident` | `1.0.27` | `(MIT OR Apache-2.0) AND Unicode-3.0` | https://crates.io/crates/unicode-ident/1.0.27 |
| `unicode-normalization` | `0.1.26` | `(MIT OR Apache-2.0) AND Unicode-3.0` | https://crates.io/crates/unicode-normalization/0.1.26 |
| `unicode-width` | `0.2.3` | `MIT OR Apache-2.0` | https://crates.io/crates/unicode-width/0.2.3 |
| `uniffi` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi/0.29.5 |
| `uniffi_bindgen` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_bindgen/0.29.5 |
| `uniffi_core` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_core/0.29.5 |
| `uniffi_internal_macros` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_internal_macros/0.29.5 |
| `uniffi_macros` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_macros/0.29.5 |
| `uniffi_meta` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_meta/0.29.5 |
| `uniffi_pipeline` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_pipeline/0.29.5 |
| `uniffi_udl` | `0.29.5` | `MPL-2.0` | https://crates.io/crates/uniffi_udl/0.29.5 |
| `universal-hash` | `0.5.1` | `MIT OR Apache-2.0` | https://crates.io/crates/universal-hash/0.5.1 |
| `ureq` | `3.6.0` | `MIT OR Apache-2.0` | https://crates.io/crates/ureq/3.6.0 |
| `ureq-proto` | `0.7.2` | `MIT OR Apache-2.0` | https://crates.io/crates/ureq-proto/0.7.2 |
| `utf8-zero` | `0.8.1` | `MIT OR Apache-2.0` | https://crates.io/crates/utf8-zero/0.8.1 |
| `vcpkg` | `0.2.15` | `MIT/Apache-2.0` | https://crates.io/crates/vcpkg/0.2.15 |
| `version_check` | `0.9.5` | `MIT/Apache-2.0` | https://crates.io/crates/version_check/0.9.5 |
| `wasi` | `0.11.1+wasi-snapshot-preview1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://crates.io/crates/wasi/0.11.1+wasi-snapshot-preview1 |
| `wasip2` | `1.0.4+wasi-0.2.12` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://crates.io/crates/wasip2/1.0.4+wasi-0.2.12 |
| `wasm-bindgen` | `0.2.130` | `MIT OR Apache-2.0` | https://crates.io/crates/wasm-bindgen/0.2.130 |
| `wasm-bindgen-macro` | `0.2.130` | `MIT OR Apache-2.0` | https://crates.io/crates/wasm-bindgen-macro/0.2.130 |
| `wasm-bindgen-macro-support` | `0.2.130` | `MIT OR Apache-2.0` | https://crates.io/crates/wasm-bindgen-macro-support/0.2.130 |
| `wasm-bindgen-shared` | `0.2.130` | `MIT OR Apache-2.0` | https://crates.io/crates/wasm-bindgen-shared/0.2.130 |
| `web-time` | `1.1.0` | `MIT OR Apache-2.0` | https://crates.io/crates/web-time/1.1.0 |
| `webpki-root-certs` | `1.0.12` | `CDLA-Permissive-2.0` | https://crates.io/crates/webpki-root-certs/1.0.12 |
| `weedle2` | `5.0.0` | `MIT` | https://crates.io/crates/weedle2/5.0.0 |
| `windows-core` | `0.62.2` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-core/0.62.2 |
| `windows-implement` | `0.60.2` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-implement/0.60.2 |
| `windows-interface` | `0.59.3` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-interface/0.59.3 |
| `windows-link` | `0.2.1` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-link/0.2.1 |
| `windows-result` | `0.4.1` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-result/0.4.1 |
| `windows-strings` | `0.5.1` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-strings/0.5.1 |
| `windows-sys` | `0.61.2` | `MIT OR Apache-2.0` | https://crates.io/crates/windows-sys/0.61.2 |
| `winnow` | `0.7.15` | `MIT` | https://crates.io/crates/winnow/0.7.15 |
| `wit-bindgen` | `0.57.1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://crates.io/crates/wit-bindgen/0.57.1 |
| `zerocopy` | `0.8.66` | `BSD-2-Clause OR Apache-2.0 OR MIT` | https://crates.io/crates/zerocopy/0.8.66 |
| `zerocopy-derive` | `0.8.66` | `BSD-2-Clause OR Apache-2.0 OR MIT` | https://crates.io/crates/zerocopy-derive/0.8.66 |
| `zeroize` | `1.9.2` | `Apache-2.0 OR MIT` | https://crates.io/crates/zeroize/1.9.2 |
| `zeroize_derive` | `1.5.0` | `Apache-2.0 OR MIT` | https://crates.io/crates/zeroize_derive/1.5.0 |
| `zmij` | `1.0.23` | `MIT` | https://crates.io/crates/zmij/1.0.23 |

## Android Dependencies

| Coordinate | Version | License | Source |
| --- | --- | --- | --- |
| `androidx.glance:glance-appwidget` | `1.1.1` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/glance |
| `androidx.glance:glance-material3` | `1.1.1` | `Apache-2.0` | https://developer.android.com/jetpack/androidx/releases/glance |
