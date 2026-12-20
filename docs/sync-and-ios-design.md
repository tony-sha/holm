# Holm 方向 2 工程详细设计方案：跨端 E2EE 同步 + iPhone 真机多平台工程（Design v2）

- **状态**：Design v2（已吸收独立只读设计审查全部 4 项 P0 / 9 项 P1 / 5 项 P2 修复）— 待 Owner 最终放行
- **上位文档**：[phase-1-design.md](./phase-1-design.md)（v3）、[model-hub-design.md](./model-hub-design.md)（v2）
- **适用范围**：
  1. **跨端 Zero-Knowledge E2EE 增量同步引擎**：新增 `crates/holm-sync`、扩展 `crates/holm-storage` 与 `crates/holm-ffi`、扩展 `HolmKit` 同步协调器与可插拔 `SyncTransport`（Folder / iCloud Drive 共享目录优先 + WebDAV / S3-R2 自托管）；
  2. **Apple iOS 18+ / macOS 15+ 真机多平台 Xcode 工程**：零外部依赖 `PBXFileSystemSynchronizedRootGroup` 原生 `apple/Holm.xcodeproj`（兼备 `apple/project.yml`）+ 无个人签名泄漏 `.xcconfig` 方案 + iOS 无透明 App Icon 生成 + `scripts/setup-ios-project.sh` 与 `scripts/check.sh` 校验闭环。

---

## 0. 审查修订摘要（v1 → v2）与架构铁律

本版本针对独立只读工程设计审查报告提出的 **4 项 P0 阻断缺陷**、**9 项 P1 工程/安全/并发问题**与 **5 项 P2 建议**完成全量修订并冻结契约：

| 编号 | v1 原设计隐患 | v2 确定性工程修复方案 |
| --- | --- | --- |
| **P0-1** | `update_record` oplog 缺少 `created_at` 且仅含变更字段，乱序到达会反序列化失败或写入残缺记录 | `update_record` oplog 补写 `created_at` 与 `is_create: false`（`insert_record` 写 `true`），反序列化对历史无该字段旧行做向后兼容回退；ingest 先对本轮全部 ops 全局按 `(hlc_ts, op_id)` 排序，非创建更新遇本地缺基础行一律暂存 `sync_pending_ops(reason = 'missing_base_record')`，绝不写入残缺半行 |
| **P0-2** | 双端冷启动安装 3 种子岛生成不同随机 ULID `rev_id` 与当前 `hlc_ts`，首次互同步必现假性分叉甚至空白种子覆写演化版 | 内置种子采用确定性哈希派生固定 `rev_id`、`op_id` 与零基线时钟 `"0000000000000000-0000-seed"`，使双端初始种子幂等命中同 `rev_id`，任何已演化版本直接平滑 Fast-Forward |
| **P0-3** | 本机无 `xcodegen`，强依赖 `project.yml` 导致工程生成阻断 | 提交基于 Xcode 16+ 原生 `PBXFileSystemSynchronizedRootGroup`（`objectVersion = 77`）的 `apple/Holm.xcodeproj/project.pbxproj`（同样实现新增 `.swift` 文件零手动改工程）；`setup-ios-project.sh` 默认零外部依赖直接复用，仅缺文件或 `--regen-xcodeproj` 时调用 `xcodegen` 或纯标准库 `python3 scripts/gen_xcodeproj.py` |
| **P0-4** | “A 端改 Schema + B 端离线写记录”导致双端 Head 永久分裂、修补版本误判分叉、合法回滚被 Gate 2 误杀及分叉胜出漏重算索引 | 改用通用 DAG 祖先关系判定 `is_ancestor(local_head, candidate)` 为 Fast-Forward 并自动将沿途 `quarantined` 标为 `resolved`；无论快进还是分叉胜出统一执行 `backfill_index_slots`；含 `rollback_target_rev_id` 的修订按 `validate_rollback` 口径校验；新入库记录若与本机现行 Head Schema 冲突则在 `FfiSyncApplyReport.schema_record_conflicts` 显式上报引导 Shaper 兼容修补 |
| **P1-1** | `codec` 字节外置且未入 AAD 认证 | 删除外层 `codec`，信封 header 后直接起密文；明文内部首字节固定 `codec_byte || payload_bytes`，严格在 Poly1305 验签通过后再按 `0x01` 解压，并设 `MAX_DECOMPRESSED_BYTES = 8 MiB` 硬上限防压缩炸弹 |
| **P1-2** | 明文信封头泄漏 `island_id` 业务命名 | 外层改为 16 字节盲化标签 `island_tag = HMAC-SHA256(MasterKey, "holm:sync:v1:island-tag:" || island_id)[0..16]`，并由 `(MasterKey, island_tag)` 派生 `IslandSyncKey`（兼顾新设备盲解未知自定义岛与全链路零业务主题泄漏），解密后强校验 `batch.island_id` 与 `island_tag` 一致 |
| **P1-3** | `project.yml` 直引 gitignored `LocalSigning.xcconfig` 导致缺文件报错，且 `Resources` 未排除 `Info.plist` | `Base.xcconfig` 设默认 `HOLM_BUNDLE_ID_PREFIX = dev.holm` 并用 `#include? "LocalSigning.xcconfig"`；资源目录排除 `Info.plist` 与 macOS-only `AppIcon.icns` |
| **P1-4** | iOS `.fileImporter` 创建书签前缺 `startAccessingSecurityScopedResource()`；Swift 6 下 `NSFileCoordinator` 同步调用阻塞协作线程池 | 书签生成前先获取作用域并 `defer` 释放；`NSFileCoordinator` 读写隔离到专用串行 `DispatchQueue` + `withCheckedThrowingContinuation`；`NSFilePresenter` 显式注销生命周期 |
| **P1-5** | `HolmAppModel.init` 先开库后读 `SecretStore` 致 `device_id` 顺序倒置；WS-B 跨期改 `LiveHolmEngineClient` 引发编译阻塞 | `HolmAppModel.init` 先初始化 `PlatformSecretStore` 持久化/读取 `device_id` 再开库；WS-B 并行期通过独立 `HolmSyncEngineClient` 协议与 Mock 编译测试，接通 `LiveHolmEngineClient+Sync` 归入 `Integrate` 阶段；补全 `TimeMachineView.swift` 与 `IslandDetailContainer.swift` 归属 |
| **P1-6** | `CorruptPayload` 落账、`seed_clock_from_db` 漏表与 `sync_pending_ops` 不动点重放未规约 | `sync_downloaded_blobs` 增 `status`（`ingested` / `corrupt_quarantined`）；`seed_clock_from_db` 补充扫描 `revisions.hlc_ts` 与 `sync_applied_ops.hlc_ts`；冻结批间全局排序与单事务不动点循环重放规则 |
| **P1-7** | `IslandStore` 热更新遗漏 `pushedArenas` / `sheetArena` 及新增岛屿列表刷新 | 只要有远端有效更新或新岛即调用 `listIslands()`；`reloadCurrentIsland()` 同步刷新 `navigationPath` 对应 `pushedArenas` 与 `sheetArena`，并在 `endGestureInteraction` / `setInputFocused(false)` 挂载 `pendingSyncRefresh` 钩子 |
| **P1-8** | `generate-app-icon.sh` 仅设 `viewBox` 四角仍透底且 `NSGraphicsContext` 不支持无 alpha 输出 | iOS 图标生成路径剥离外框圆角并全铺渐变背景，经 `CGContext(noneSkipLast)` + `ImageIO` 导出严格 24-bit RGB 无 Alpha PNG 并通过 `sips -g hasAlpha == no` 校验 |
| **P1-9** | 切换空后端时 `sync_reset_push_cursor()` 无法重推曾由远端同步入库的数据 | 新增 `sync_synthesize_full_oplog_baseline(now_ms)` 从全库现存岛屿/版本/记录按原始 HLC 幂等合成基线 `oplog` 并清空 `sync_downloaded_blobs` |
| **P2-1~5** | Base32 长度/CRC16 口径、路径穿越校验、`seq` 跳跃容忍、WebDAV/S3 边缘报文、`VisionKit` 跨平台宏、5 项测试缺口 | 冻结 71 字符（`HLMK1-` + 55 Base32 字符 + 短横线）与 CRC-16/CCITT-FALSE；严格 `[A-Za-z0-9_.-]` 校验且容忍 `seq` 空洞；补齐无 `displayname` 回退、逐级 `MKCOL`、RFC 3986 `continuation-token` 编码、`#if os(iOS)` 隔离与全部 5 项测试矩阵用例 |

### 不可妥协的架构铁律

1. **Rust 零 `tokio` / 零网络 IO / 零跨 FFI 异步回调**：`holm-sync` 保持纯同步确定性计算，所有 `NSFileCoordinator` 协调读写、iCloud `.icloud` 唤醒及 WebDAV/R2 `URLSession` 网络传输一律由 Swift `SyncCoordinator` 异步驱动（控制反转 IoC）。
2. **扁平 UniFFI + Swift 6.3 严格并发**：所有新增 FFI 类型为扁平 `uniffi::Record` / `uniffi::Enum`（`Vec<u8>` / `String` / `u64` / `i64`），零 `serde_json::Value`、零递归；Swift 同步栈全量启用 `SwiftLanguageMode.v6`，所有传输层遵循 `Sendable`。
3. **Zero-Knowledge E2EE（全链路明文/业务标识不离端）**：32-byte `MasterKey` 仅存于平台 `SecretStore`；外层信封头只暴露盲化 `island_tag`（16 bytes）与 `key_fingerprint`（8 bytes），所有 `island_id`、记录 payload、Field HLC、IR JSON、Patch 与摘要全量封入 XChaCha20-Poly1305 密文。
4. **无付费 Apple ID 门槛**：以 SwiftUI `.fileImporter(.folder)` + Security-Scoped Bookmark + `NSFileCoordinator` 作为 iCloud Drive / 共享文件夹零权限门槛主方案，免费 Personal Team 真机即可实现 Mac ↔ iPhone 秒级同步。

---

## 1. 总体分层与控制反转数据流

```mermaid
flowchart TB
    subgraph SwiftUI["SwiftUI 多平台薄壳 (iOS 18+ / macOS 15+)"]
        Hub["HolmHubView / RootView\n同步状态胶囊 & 分叉/冲突提醒条"]
        Settings["SyncSettingsView & PairingView\n12词/Base32/扫码配对 + 后端配置"]
        Detail["IslandDetailContainer & TimeMachineView\nFormDraftStore + 滚动位置无损热更新"]
    end

    subgraph SwiftSync["Swift 异步同步栈 (HolmKit/Sync, Swift 6)"]
        Coord["SyncCoordinator (SyncWorker actor + @MainActor 状态)\n防抖推拉 + 串行锁 + 台账去重"]
        T1["FolderSyncTransport\nSecurity-Scoped Bookmark\n独立 DispatchQueue NSFileCoordinator + .icloud 唤醒"]
        T2["WebDavSyncTransport / S3SyncTransport\n纯 Swift URLSession + CryptoKit SigV4"]
        Secrets["PlatformSecretStore\nKeychainStore 或 0700/0600 FileSecretStore"]
    end

    subgraph RustCore["Rust 纯同步内核 (holm-ffi + holm-sync + holm-storage + holm-validator)"]
        FFI["HolmEngine (UniFFI)\nsync_prepare_push / sync_mark_pushed / sync_ingest_remote_blobs"]
        Crypto["holm-sync Crypto\nBIP39 / Base32 / HKDF-SHA256 / XChaCha20-Poly1305"]
        Merge["holm-sync Merge Engine\n全局有序 + 不动点重放 + 字段级 HLC LWW + Revision DAG"]
        Gate["holm-validator\nGate 2 + Gate 3 (Backup Shadow Dry-Run)"]
        DB[("SQLite WAL\nislands / revisions / records(+deleted_hlc) / oplog\n+ sync_* 表")]
    end

    Hub --> Coord
    Settings --> Coord
    Settings --> Secrets
    Detail <-->|"热更新重拉 Arena\n保留 FormDraftStore"| Coord
    Coord -->|"同步 FFI 调用\n(传入 master_key 字节)"| FFI
    Coord --> T1
    Coord --> T2
    T1 -->|"读写 <hlc>-<dev>.holmblob"| CloudDir[("iCloud Drive / 共享文件夹")]
    T2 -->|"PUT / GET / PROPFIND / ListObjectsV2"| RemoteSrv[("WebDAV / Cloudflare R2 / S3")]
    FFI --> Crypto --> Merge --> Gate --> DB
```

---

## 2. 纯 Rust `holm-sync` 引擎详细设计

### 2.1 Crate 划分与纯 Rust 依赖约束

在 workspace 新增 `crates/holm-sync`，仅依赖纯 Rust、可无痛交叉编译至 `aarch64-apple-ios` / `aarch64-apple-ios-sim` / `aarch64-apple-darwin` 的密码学与编解码库（**零 `tokio`、零 `reqwest`、零 OpenSSL/C 汇编依赖**）：

```toml
# crates/holm-sync/Cargo.toml 核心依赖
[dependencies]
holm-ir = { path = "../holm-ir" }
holm-runtime = { path = "../holm-runtime" }
holm-storage = { path = "../holm-storage" }
holm-validator = { path = "../holm-validator" }
chacha20poly1305 = "0.10"   # XChaCha20-Poly1305 AEAD
hkdf = "0.12"               # HKDF-SHA256
hmac = "0.12"               # Key fingerprint & blinded island_tag
sha2 = "0.10"
bip39 = "2.1"               # 12-word English mnemonic + checksum
data-encoding = "2.6"       # RFC 4648 Base32 / Base64url (no-pad)
flate2 = { version = "1.0", default-features = false, features = ["rust_backend"] } # 纯 Rust deflate
getrandom = "0.2"           # Apple SecRandomCopyBytes
subtle = "2.6"              # 恒定时间指纹比对
zeroize = { version = "1.8", features = ["derive"] } # 内存密钥自动擦除
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
thiserror = "2.0"
```

> **设备 ID 持久化契约**：
> 现有 [`HolmStorage::open`](../crates/holm-storage/src/lib.rs#L40) 在未传 `node_id` 时每次冷启动生成随机 `HlcClock` 节点 ID，而 [`HolmStorage::open_with_node_id`](../crates/holm-storage/src/lib.rs#L45) 已预留显式 `node_id` 构造器。因此 `holm-ffi` 补充 `HolmEngine::open_with_device_id(db_path: String, device_id: String)`（校验 `device_id` 仅含 `[A-Za-z0-9_.-]` 且长度 `1..=128`），Swift 侧必须**先初始化 `PlatformSecretStore`** 获取或生成并持久化 `"holm.sync.device_id.v1"`，再打开 `HolmEngine`，确保同一设备 `HlcClock.node_id` 跨重启稳定。

---

### 2.2 密钥体系与配对协议（Zero-Knowledge E2EE）

#### 2.2.1 `MasterKey` 生成、BIP39 12 词与 Base32 恢复码统一模型

1. **方式 A：BIP39 12 词助记词（首次初始化默认推荐）**
   - CSPRNG 生成 16 字节高熵 `entropy_16b`；
   - 按标准 BIP39 英文 2048 词表生成 12 个助记词（含 SHA-256 4-bit 校验和）；
   - 确定性派生 32-byte `MasterKey`：
     $$\text{MasterKey}_{32} = \text{HKDF-SHA256}(\text{ikm} = \text{entropy}_{16},\ \text{salt} = \text{"holm-sync-v1-master"},\ \text{info} = \text{"master-key-from-bip39-12w"})[0..32]$$
   - 存入 `PlatformSecretStore["holm.sync.master_key.v1"]` 与 `PlatformSecretStore["holm.sync.mnemonic.v1"]`。

2. **方式 B：Base32 恢复码（直接编码 32-byte `MasterKey`，精确冻结 71 字符）**
   - 组包 34 字节：`payload = master_key_32b || crc16_ccitt_false_be(master_key_32b)`；
   - CRC-16 变体严格冻结为 **CRC-16/CCITT-FALSE**（`poly = 0x1021`, `init = 0xFFFF`, `refin = false`, `refout = false`, `xorout = 0x0000`）；
   - 使用 RFC 4648 大写无填充 Base32 编码 34 字节得到精确 **55 个 Base32 字符**（$\lceil 34 \times 8 / 5 \rceil = 55$），加前缀 `"HLMK1-"` 并每 5 字符用 `'-'` 分组，总长 **71 字符**（例如 `HLMK1-XXXXX-XXXXX-...-XXXXX`，共 11 组 5 字符）。

3. **方式 C：跨端扫码配对 URI（零凭证外泄）**
   - 二维码内容：`holm://pair/v1?k=<base64url_no_pad(master_key_32b)>`
   - 仅编码 32-byte `MasterKey`，**绝不**携带 WebDAV 密码、S3 Secret 或岛屿名；内存中的敏感缓冲区均用 `Zeroizing<[u8; 32]>` 包装，离开作用域即自动清零。

#### 2.2.2 密钥派生（盲化岛屿路由 + 按岛屿隔离密钥）

为彻底消除外层信封头对自定义 `island_id` 业务主题的泄漏（如健康/财务岛屿名称），同时保证**新加入设备仅凭 `MasterKey` 即可在不知晓 `island_id` 的情况下解密创岛密文**，采用二级确定性派生：

1. **盲化岛屿标签 `IslandTag`（16 bytes / 128-bit）**：
   $$\text{IslandTag} = \text{HMAC-SHA256}(\text{key} = \text{MasterKey},\ \text{data} = \text{"holm:sync:v1:island-tag:"} \parallel \text{island\_id})[0..16]$$
   - 对未持有 `MasterKey` 的云盘/WebDAV/S3 服务端而言，`IslandTag` 为 16 字节伪随机不可逆比特串，彻底隐匿 `island_id`。
2. **按岛屿隔离的同步密钥 `IslandSyncKey`（32 bytes）**：
   $$\text{IslandSyncKey} = \text{HKDF-SHA256}(\text{ikm} = \text{MasterKey},\ \text{salt} = \text{"holm-sync-v1-island-salt"},\ \text{info} = \text{"holm:sync:v1:island-tag-key:"} \parallel \text{IslandTag})[0..32]$$
   - 不同 `island_id` 映射密码学独立的 `IslandTag`，进而派生完全隔离的 `IslandSyncKey`；
   - 解密端从信封头读取 16 字节 `IslandTag` 即可派生 `IslandSyncKey` 完成解密，并在解密出明文 `SyncDeltaBatch` 后**强制验证** `HMAC-SHA256(MasterKey, "holm:sync:v1:island-tag:" || batch.island_id)[0..16] == header.island_tag`，防止密文跨岛挪用。
3. **密钥指纹 `KeyFingerprint`（8 bytes）**：
   $$\text{KeyFingerprint} = \text{HMAC-SHA256}(\text{key} = \text{MasterKey},\ \text{data} = \text{"holm:sync:v1:key-fingerprint"})[0..8]$$
   - 解密前使用 `subtle::ConstantTimeEq` 校验，及时发现多端配对密钥不一致。

---

### 2.3 `SyncEnvelope` 线格式与 XChaCha20-Poly1305 AEAD 规范

每个 `.holmblob` 文件为不可变二进制信封（所有整型均为 Big-Endian，外层无未认证元数据）：

```text
Offset  Size      Field             Description
------  --------  ----------------  ---------------------------------------------------
0       4         magic             ASCII "HLM1" (0x48 0x4C 0x4D 0x31)
4       1         envelope_version  0x01
5       8         key_fingerprint   HMAC-SHA256(MasterKey, "holm:sync:v1:key-fingerprint")[0..8]
13      16        island_tag        HMAC-SHA256(MasterKey, "holm:sync:v1:island-tag:" || island_id)[0..16]
29      2         device_id_len     u16 BE (1..=128)
31      M         device_id         UTF-8 device_id (strictly [A-Za-z0-9_.-])
31+M    8         seq               u64 BE (per-device monotonic hint; receiver tolerates gaps)
39+M    24        nonce             24-byte CSPRNG random nonce for XChaCha20-Poly1305
63+M    C         ciphertext        XChaCha20-Poly1305(plaintext = codec_byte || batch_bytes) + 16B Tag
```

- **规范长度前缀 AAD（全头绑定认证）**：
  ```rust
  fn build_canonical_aad(
      envelope_version: u8,
      key_fingerprint: &[u8; 8],
      island_tag: &[u8; 16],
      device_id: &str,
      seq: u64,
  ) -> Vec<u8> {
      let mut aad = Vec::with_capacity(1 + 8 + 16 + 4 + device_id.len() + 8);
      aad.push(envelope_version);
      aad.extend_from_slice(key_fingerprint);
      aad.extend_from_slice(island_tag);
      aad.extend_from_slice(&(device_id.len() as u32).to_be_bytes());
      aad.extend_from_slice(device_id.as_bytes());
      aad.extend_from_slice(&seq.to_be_bytes());
      aad
  }
  ```
- **明文内 `codec_byte` 与防压缩炸弹（Zip Bomb）守则**：
  - 明文第 0 字节为 `codec_byte`：`0x00` 表示未压缩 UTF-8 JSON；`0x01` 表示原始 deflate 压缩 JSON；
  - 接收端**必须**先通过 Poly1305 认证解密得到明文后，才检查 `codec_byte`；
  - 当 `codec_byte == 0x01` 时，使用受限读取器（`.take(MAX_DECOMPRESSED_BYTES + 1)`，**`MAX_DECOMPRESSED_BYTES = 8 * 1024 * 1024`（8 MiB）**）流式解压，超限即中止并映射为 `CorruptPayload`。
- **`seq` 容错与字符集校验**：
  - `device_id` 与文件名 `file_name` 严禁含 `/`、`\`、`..` 或前导 `.`，仅允许 `[A-Za-z0-9_.-]`；
  - `seq` 仅用于 AAD 绑定，**接收端绝不因分批失败重试、多岛拆包或设备重装导致的 `seq` 空洞/归零而拒收合法信封**（幂等去重严格由内部 `op_id` 主导）。
- **明文 `SyncDeltaBatch` 结构**：
  ```rust
  #[derive(Debug, Clone, Serialize, Deserialize)]
  pub struct SyncDeltaBatch {
      pub batch_version: u8, // 1
      pub island_id: String, // 解密后与 header.island_tag 交叉校验
      pub device_id: String, // 解密后与 header.device_id 交叉校验
      pub seq: u64,          // 解密后与 header.seq 交叉校验
      pub min_hlc: String,
      pub max_hlc: String,
      pub ops: Vec<SyncOpEnvelope>,
  }
  ```
  - 单批拆分上限：`MAX_OPS_PER_BLOB = 200` 且未压缩 JSON ≤ `512 KiB`（单条超大 `revision_commit` 独立成批）。

---

### 2.4 确定性增量合并算法（无缝复用并修复 Phase 1 表结构）

#### 2.4.1 `holm-storage` Schema Migration v2 与 `oplog` 载荷补全

基于 [`crates/holm-storage/src/schema.rs`](../crates/holm-storage/src/schema.rs) 已有四表（`islands`、`revisions`、`records`、`oplog`），通过 `PRAGMA user_version` 执行幂等增量迁移：

```sql
-- Migration v1 -> v2 (executed idempotently in HolmStorage initialization)
ALTER TABLE records ADD COLUMN deleted_hlc TEXT;
UPDATE records SET deleted_hlc = hlc_ts WHERE deleted_at IS NOT NULL AND deleted_hlc IS NULL;

ALTER TABLE revisions ADD COLUMN hlc_ts TEXT;
ALTER TABLE revisions ADD COLUMN device_id TEXT;

CREATE TABLE IF NOT EXISTS sync_applied_ops (
    op_id      TEXT PRIMARY KEY,
    island_id  TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    hlc_ts     TEXT NOT NULL,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_pending_ops (
    op_id        TEXT PRIMARY KEY,
    island_id    TEXT NOT NULL,
    device_id    TEXT NOT NULL,
    hlc_ts       TEXT NOT NULL,
    op_kind      TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    reason       TEXT NOT NULL, -- 'missing_island' | 'missing_parent_revision' | 'missing_base_record'
    received_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sync_pending_island_hlc
    ON sync_pending_ops (island_id, hlc_ts ASC, op_id ASC);

CREATE TABLE IF NOT EXISTS revision_branches (
    branch_rev_id   TEXT PRIMARY KEY REFERENCES revisions(rev_id),
    island_id       TEXT NOT NULL REFERENCES islands(island_id),
    base_rev_id     TEXT,
    hlc_ts          TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    summary         TEXT NOT NULL,
    status          TEXT NOT NULL, -- 'active_fork' | 'resolved' | 'quarantined'
    diagnostic_json TEXT,
    detected_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_revision_branches_island_status
    ON revision_branches (island_id, status);

CREATE TABLE IF NOT EXISTS sync_downloaded_blobs (
    blob_name   TEXT PRIMARY KEY,
    etag        TEXT,
    size_bytes  INTEGER,
    status      TEXT NOT NULL DEFAULT 'ingested', -- 'ingested' | 'corrupt_quarantined'
    ingested_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_device_state (
    device_id     TEXT PRIMARY KEY,
    last_push_seq INTEGER NOT NULL DEFAULT 0,
    updated_at    INTEGER NOT NULL
);
```

**同期必改项（修补 P0-1 & P1-6）**：
1. **[`crates/holm-storage/src/records.rs`](../crates/holm-storage/src/records.rs)**：
   - `insert_record`：`oplog.payload_json` 追加 `"is_create": true`；
   - `update_record`：`oplog.payload_json` 补写 `"created_at": existing.created_at` 与 `"is_create": false`；
   - `soft_delete_record`：`UPDATE records` 同步设置 `deleted_hlc = ?2`；
   - `RecordUpsertPayload` 反序列化兼容历史无 `created_at`/`is_create` 的 Phase 1 老记录：`created_at: Option<i64>`（缺省回退 `updated_at`）、`is_create: Option<bool>`（缺省为 `None`，若本地无基础行且未标记 `is_create: true` 同样安全暂存 `sync_pending_ops` 等前置创建操作到达）。
2. **[`crates/holm-storage/src/lib.rs`](../crates/holm-storage/src/lib.rs)**：
   - `seed_clock_from_db` 除查询 `records.hlc_ts` 与 `oplog.hlc_ts` 外，**一并扫描 `MAX(hlc_ts)` from `revisions` 与 `sync_applied_ops`**，确保冷启动逻辑时钟严格单调不倒退。

#### 2.4.2 种子岛屿确定性安装（修补 P0-2：消除冷启动假性分叉）

修改 [`crates/holm-ffi/src/lib.rs`](../crates/holm-ffi/src/lib.rs#L57-L82) 的 `install_seed_if_empty`（调用 `HolmStorage::install_deterministic_seed`）：
- 计算种子规范哈希：`digest = SHA-256("holm:seed:v1:" || island_id || "\0" || canonical_ir_json)`（其中 `canonical_ir_json` 为 `IslandIr` 经 `serde_json::to_string` 序列化，确保跨端空白字符无关）；
- 确定性生成：
  - `seed_rev_id`：固定 26 字符合法 Crockford Base32 ULID，前 10 字符固定 `"0000000000"`，后 16 字符由 `digest[0..10]` 编码；
  - `seed_op_id`：由 `SHA-256("holm:seed-op:v1:" || ...)` 同样编码为固定 `"0000000000..."` 26 字符 ULID；
  - `seed_hlc_ts`：**固定为 `"0000000000000000-0000-seed"`**，`created_at = 0`；
- **效果证明**：Mac 与 iPhone 各自冷启动安装内置 3 种子岛时生成完全相同的 `(rev_id, op_id, hlc_ts)`；即使 Mac 已演进至 `rev_mac_2` 而 iPhone 刚首次安装后配对，双方互同步时 `seed_rev_id` 直接幂等命中并跳过，`rev_mac_2` 命中 `parent == seed_rev_id == local_head` 平滑 Fast-Forward，**绝不出现空白种子覆盖演化版本或假分叉**！

#### 2.4.3 全局有序、不动点重放与字段级 HLC LWW + 墓碑 Semilattice

1. **HLC 全序比较**：
   [`HlcClock::parse`](../crates/holm-storage/src/hlc.rs#L75) 解析为 `(ts_ms, counter, node_id)` 元组比较，无法解析时回退字节序比较。
2. **`sync_ingest_remote_blobs` 单事务流水线（修补 P0-1 & P1-6）**：
   - **Stage A（无库锁纯内存解密）**：逐一验证 `SyncEnvelope` 帧头、恒定时间比对 `key_fingerprint`、派生 `IslandSyncKey`、Poly1305 解密、`codec_byte` 受限解压（≤ 8 MiB）、校验内部 `island_id`/`device_id`/`seq` 与信封头匹配。解密/验签失败记录入 `blob_failures` 且不落库。
   - **Stage B（单 SQLite 事务内全局排序 + 不动点循环重放）**：
     1. 取出所有来自 `sync_pending_ops` 的历史待重放 ops，与本轮解密所得全部 `ops` 合并；
     2. 按 `(compare_hlc(&op.hlc_ts, ...), &op.op_id)` **全局升序**排序；
     3. 跳过已在 `sync_applied_ops` 中的 `op_id`（记入 `skipped_duplicate_ops_count`）；
     4. 执行**不动点循环（Fixed-Point Loop）**（每轮仅当至少有 1 条 op 成功落地时继续下一轮，至多迭代直至无进展，防止无限循环）：
        - **先处理 `revision_commit`**（见 §2.5 状态机，缺失 `parent_rev_id` 则暂存 `sync_pending_ops(reason = 'missing_parent_revision')`）；
        - **再处理 `record_upsert` / `record_delete`**：
          - 若所属 `island_id` 尚不存在 → 暂存 `sync_pending_ops(reason = 'missing_island')`；
          - **`record_upsert`**：
            - 若本地无该 `(island_id, entity, record_id)` 行：
              - 仅当 `is_create == Some(true)`（或显式为全量创生操作）时直接插入：`created_at = op.created_at.unwrap_or(op.updated_at)`，提取 `IndexSlotBinding`；
              - 若 `is_create != Some(true)`（即 `update_record` 跨轮先于 `insert_record` 到达）：**暂存 `sync_pending_ops(reason = 'missing_base_record')`**，绝不写入缺字段半行！
            - 若本地已存在该行：
              - **逐字段 LWW**：对每个 `(k, remote_val)`，比较 `remote_f_hlc` 与 `local.field_hlcs.get(k)`，严格更大者覆盖 `payload[k]` 与 `field_hlcs[k]`；未在 `changed_fields` 中的本地并发字段原封保留；
              - **墓碑不可复活不变量**：若 `local.deleted_at.is_some()`，无论 `op.hlc_ts` 大小，**绝不将 `deleted_at` / `deleted_hlc` 置回 `NULL`**（Delete-Wins）；
              - 重算 `IndexSlotBinding` 索引列；
          - **`record_delete`**：
            - 若本地无该行（删除先于创建乱序到达）：立即写入带 `deleted_at` 与 `deleted_hlc = op.hlc_ts` 的墓碑占位行（`payload_json = "{}"`），后续滞后到达的 `insert_record` 命中已有墓碑行，永不复活！
            - 若本地已存在该行：写入或推进为较大 `hlc_ts` 的 `deleted_at` 与 `deleted_hlc`；
          - 将成功消费的 `op_id` 写入 `sync_applied_ops`（若此前在 `sync_pending_ops` 中则删除之），并调用 `HlcClock::observe(&op.hlc_ts)`（若 `remote_ts_ms > now_ms + 86_400_000` 则追加时钟超前告警到 `warnings`）；**绝不写入本地 `oplog`**。
     5. 对本轮新增/更新了记录且尚未切换过 Revision 的岛屿，用当前 `head_rev_id` IR 对受影响记录执行一次只读 Schema 兼容性检查，若发现不兼容记录（如“A 端已删旧枚举值 + B 端刚写入该旧枚举记录”），写入 `SyncApplyReport.schema_record_conflicts`。

---

### 2.5 Revision DAG 同步、Gate 2+3 强校验与并发分叉收敛（修补 P0-4）

```mermaid
flowchart TD
    In["收到远端 revision_commit\n(rev_id, parent_rev_id, rollback_target_rev_id?, ir_json)"] --> Exists{"rev_id 已在本地\nrevisions 表?"}
    Exists -- "是" --> Skip["幂等跳过 (仅补登 sync_applied_ops)"]
    Exists -- "否" --> ParentCheck{"parent_rev_id == NULL\n或已在本地 revisions?"}
    ParentCheck -- "否 (祖先缺失)" --> Park["暂存 sync_pending_ops\n(reason='missing_parent_revision')"]
    ParentCheck -- "是" --> ValMode{"含 rollback_target_rev_id?"}
    ValMode -- "是 (Time Machine 回滚)" --> ValRB["调用 validate_rollback\n(Gate 2 base=None + Gate 3 Backup Dry-Run)"]
    ValMode -- "否 (普通改版/建岛)" --> ValCand["调用 validate_candidate\n(Some(parent_ir), &ir, Some(&storage))"]
    ValRB -- "不通过" --> Quarantine
    ValCand -- "不通过" --> Quarantine["写入 revisions + revision_branches\n(status='quarantined', 附脱敏 DiagnosticError)\n绝不推进 islands.head_rev_id!"]
    ValRB -- "通过" --> Rel
    ValCand -- "通过" --> Rel{"通用 DAG 祖先关系判定"}
    Rel -- "island 不存在" --> Create["事务写 islands + revisions\n标记 affected + schema_updated"]
    Rel -- "is_ancestor(local_head, rev_id)" --> FF["Fast-Forward:\n写 revisions + 推进 head_rev_id\n沿祖先链自动将原 quarantined 标为 resolved\n执行 backfill_index_slots"]
    Rel -- "is_ancestor(rev_id, local_head)" --> Hist["仅补写 revisions 历史行\n不倒退 head_rev_id"]
    Rel -- "互不为祖先 (并发分叉)" --> Fork["两版均保留在 revisions\n按 (hlc_ts, rev_id) 全序选定统一 head_rev_id\n若切换 head 必须执行 backfill_index_slots\n败方写入 revision_branches(active_fork)"]
```

**核心修补说明**：
1. **通用 DAG 祖先 快进 + 自动解封 Quarantine**：假设 `rev_2`（删枚举值）因本地记录 `R_ios` 在 B 端被 `quarantined`（B 端停在 `rev_1`），随后 A 端发布修补版 `rev_3`（`parent = rev_2`，兼容 `R_ios`）。B 端收到 `rev_3` 时，`is_ancestor(rev_1, rev_3)` 为真（`rev_1 -> rev_2 -> rev_3`），直接走 **Fast-Forward** 推进至 `rev_3` 并自动将 `rev_2` 从 `quarantined` 转为 `resolved`，彻底消除双端 Head 永久分裂！
2. **回滚校验一致性**：当远端 `revision_commit` 来自 `append_rollback_revision`（含 `rollback_target_rev_id`），复用 [`validate_rollback`](../crates/holm-validator/src/lib.rs#L47)（Gate 2 `base_ir = None` + Gate 3），与本机回滚行为 100% 等价。
3. **分叉切换索引重算**：无论 Fast-Forward 还是 Fork 胜出导致 `head_rev_id` 变更，均在事务中比对新旧 `IndexSlotBinding` 并调用 `backfill_index_slots`。
4. **全量基线合成（修补 P1-9）**：新增 `sync_synthesize_full_oplog_baseline(now_ms: i64) -> Result<u64, HolmFfiError>`，当用户将数据库（含从其他设备拉取来的数据）迁移到全新空 WebDAV / S3 后端时，按 `islands` / `revisions`（拓扑序）/ `records`（含墓碑）幂等补全缺失的基线 `oplog` 行、将全部 `oplog.synced_at` 复位为 `NULL` 并清空 `sync_downloaded_blobs`，确保新后端收到完整可恢复历史。

---

### 2.6 控制反转 UniFFI 接口契约（`crates/holm-ffi/src/sync.rs`）

1. **构造器**：`HolmEngine::open_with_device_id(db_path: String, device_id: String) -> Result<Arc<Self>, HolmFfiError>`
2. **顶层密钥纯函数**：
   - `sync_generate_identity() -> Result<FfiSyncKeyBundle, HolmFfiError>`
   - `sync_import_key_material(input: String) -> Result<FfiSyncKeyBundle, HolmFfiError>`
   - `sync_describe_master_key(master_key: Vec<u8>) -> Result<FfiSyncKeyBundle, HolmFfiError>`
3. **`HolmEngine` 实例方法**：
   - `sync_prepare_push(&self, device_id: String, master_key: Vec<u8>) -> Result<Vec<FfiEncryptedDeltaBlob>, HolmFfiError>`
   - `sync_mark_pushed(&self, op_ids: Vec<String>, now_ms: i64) -> Result<u64, HolmFfiError>`
   - `sync_ingest_remote_blobs(&self, blobs: Vec<FfiRemoteSyncBlob>, master_key: Vec<u8>, now_ms: i64, tz_offset_secs: i32) -> Result<FfiSyncApplyReport, HolmFfiError>`
   - `sync_list_downloaded_blobs(&self) -> Result<Vec<String>, HolmFfiError>`
   - `sync_mark_blobs_downloaded(&self, blobs: Vec<FfiDownloadedBlobRecord>, now_ms: i64) -> Result<(), HolmFfiError>`
   - `sync_list_revision_branches(&self, island_id: String) -> Result<Vec<FfiRevisionBranchInfo>, HolmFfiError>`
   - `sync_resolve_revision_branch(&self, branch_rev_id: String) -> Result<(), HolmFfiError>`
   - `sync_pending_push_count(&self) -> Result<u64, HolmFfiError>`
   - `sync_reset_push_cursor(&self) -> Result<u64, HolmFfiError>`
   - `sync_synthesize_full_oplog_baseline(&self, now_ms: i64) -> Result<u64, HolmFfiError>`
4. **`FfiSyncApplyReport` & `FfiDownloadedBlobRecord` 核心字段**：
   - `FfiEncryptedDeltaBlob` 移除暴露主题的 `island_id` 明文文件名要求，外层文件名严格为 `"{max_hlc}-{device_id}.holmblob"`（且校验字符集 `[A-Za-z0-9_.-]`）；
   - `FfiDownloadedBlobRecord` 新增 `status: FfiDownloadedBlobStatus`（`Ingested` | `CorruptQuarantined`）；
   - `FfiSyncApplyReport` 新增 `schema_record_conflicts: Vec<FfiSchemaRecordConflict>`（当远端 `record_upsert` 与本机现行 `head_rev_id` Schema 不兼容时上报脱敏 `(island_id, entity, field_name, code, hint)`，不含任何业务数据明文）。
   - [`crates/holm-ffi/src/error.rs`](../crates/holm-ffi/src/error.rs) 增加 `HolmFfiError::Sync { message: String }`。

---

## 3. Swift 侧可插拔 `SyncTransport` 与 `SyncCoordinator`

### 3.1 `HolmSyncEngineClient` 独立解耦协议（修补 P1-5）

为使 WS-B 在 WS-A 重新生成 `holm_ffi.swift` 之前即可零阻塞并行开发并跑通 `swift test`，在 `HolmKit/Sources/HolmKit/Sync/HolmSyncEngineClient.swift` 定义正交同步协议（**不修改现有 `HolmEngineClient.swift` 主干接口**）：

```swift
public protocol HolmSyncEngineClient: Sendable {
    func syncPreparePush(deviceId: String, masterKey: Data) async throws -> [EncryptedDeltaBlob]
    func syncMarkPushed(opIds: [String], nowMs: Int64) async throws -> UInt64
    func syncIngestRemoteBlobs(
        blobs: [RemoteSyncBlobInput],
        masterKey: Data,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SyncApplyReport
    func syncListDownloadedBlobs() async throws -> [String]
    func syncMarkBlobsDownloaded(_ records: [DownloadedBlobRecord], nowMs: Int64) async throws
    func syncListRevisionBranches(islandId: String) async throws -> [RevisionBranchInfo]
    func syncResolveRevisionBranch(branchRevId: String) async throws
    func syncPendingPushCount() async throws -> UInt64
    func syncSynthesizeFullOplogBaseline(nowMs: Int64) async throws -> UInt64
}
```
在 `Integrate` 汇合阶段，再于 `LiveHolmEngineClient.swift`（及其扩展 `LiveHolmEngineClient+Sync.swift`）接入真实 `HolmEngine` UniFFI 方法；同时调整 [`HolmAppModel.init`](../apple/HolmApp/Shared/HolmApp.swift#L41-L67) 初始化顺序：**先构造 `PlatformSecretStore`，加载/生成并持久化 `"holm.sync.device_id.v1"`，再调用 `LiveHolmEngineClient(dbPath: dbPath, deviceId: deviceId)`**。

### 3.2 Backend 1：Folder / iCloud Drive 共享目录同步（`FolderSyncTransport`）

1. **安全作用域书签创建与平台隔离（修补 P1-4）**：
   - 在 SwiftUI `.fileImporter(isPresented:allowedContentTypes: [.folder])` 回调收到 `url` 后、生成 Bookmark **之前**，必须先请求安全作用域：
     ```swift
     let didStart = url.startAccessingSecurityScopedResource()
     defer { if didStart { url.stopAccessingSecurityScopedResource() } }
     #if os(macOS)
     let bookmark = try url.bookmarkData(options: [.withSecurityScope], includingResourceValuesForKeys: nil, relativeTo: nil)
     #else
     let bookmark = try url.bookmarkData(options: [.minimalBookmark], includingResourceValuesForKeys: nil, relativeTo: nil)
     #endif
     ```
     （iOS 真机若未先 `startAccessingSecurityScopedResource()` 直接调用 `bookmarkData`，会直接触发 `NSCocoaErrorDomain Code=257` 无权限异常。）
2. **Swift 6 非阻塞 `NSFileCoordinator` 与 `NSFilePresenter` 生命周期**：
   - **禁止**在 `actor` 或 Swift 并发协作线程上直接同步调用 `NSFileCoordinator.coordinate(...)`；统一封装为独立串行队列桥接：
     ```swift
     private let coordinatorQueue = DispatchQueue(label: "dev.holm.sync.file-coordinator")
     private func coordinateReading<T: Sendable>(at url: URL, _ work: @escaping @Sendable (URL) throws -> T) async throws -> T {
         try await withCheckedThrowingContinuation { continuation in
             coordinatorQueue.async {
                 let coordinator = NSFileCoordinator(filePresenter: self.presenter)
                 var coordError: NSError?
                 var result: Result<T, Error>?
                 coordinator.coordinate(readingItemAt: url, options: .withoutChanges, error: &coordError) { safeURL in
                     result = Result { try work(safeURL) }
                 }
                 if let coordError { continuation.resume(throwing: coordError); return }
                 continuation.resume(with: result ?? .failure(SyncTransportError.coordinationCancelled))
             }
         }
     }
     ```
   - `FolderFilePresenter` 继承 `NSObject, NSFilePresenter, @unchecked Sendable`（使用独立 `OperationQueue` 且 `maxConcurrentOperationCount = 1`），显式提供 `startObserving()` / `stopObserving()`（调用 `NSFileCoordinator.removeFilePresenter(self)`）并在 `deinit` 防御性注销；
   - 文件名严格白名单校验 `isValidSafeFileName(_ name: String)`：仅允许 `[A-Za-z0-9_.-]`、后缀 `.holmblob`、禁止 `/`、`\`、`..` 与前导 `.`；
   - 对未下载的 iCloud 占位文件 `.(.+\.holmblob)\.icloud`，调用 `FileManager.default.startDownloadingUbiquitousItem(at:)` 唤醒下载；写入则先落隐藏临时文件 `.tmp.<uuid>` 并 `fsync` 后原子 `replaceItemAt` 至 `<max_hlc>-<device_id>.holmblob`。

### 3.3 Backend 2：WebDAV & S3 / Cloudflare R2 边缘兼容（修补 P2-3）

- **`WebDavSyncTransport`**：
  - `PROPFIND (Depth: 1)` 解析时，若服务端（如 Nginx / Alist）缺失 `<D:displayname>`，自动回退提取 URL 解码后的 `<D:href>` 末段路径作为 `fileName`（过滤目录自身 URL）；
  - 目录不存在时**逐级发送 `MKCOL`**（如先 `/holm/` 再 `/holm/sync/`，忽略 `405 Method Not Allowed` / `301` 已存在）；
  - 凭证（用户名、密码/Token）存 `PlatformSecretStore`，仅在构建 `URLRequest` 瞬间注入。
- **`S3SyncTransport`（原生 `CryptoKit` SigV4）**：
  - `ListObjectsV2` 翻页参数 `continuation-token` 常含 `+`、`/`、`=`，构造 Canonical Query String 时**强制按 RFC 3986 非保留字符集 `A-Za-z0-9-._~` 执行自定义百分号编码**（禁用默认 `CharacterSet.urlQueryAllowed`），确保不会报 403 `SignatureDoesNotMatch`。

### 3.4 `SyncCoordinator` 与 `IslandStore` 热更新联动（修补 P1-6 / P1-7 / P2-4）

- **台账处理规则**：仅 `InvalidFrame` / `KeyFingerprintMismatch` / `AuthenticationFailed` 不写入 `sync_downloaded_blobs`（允许更正密钥后重试）；`CorruptPayload` 写入 `status = .corruptQuarantined` 防止后台轮询死循环重下，并在设置页提供「清空下载缓存并重试」。
- **`IslandStore` 热更新补全**：
  1. `applySyncReport(_ report: SyncApplyReport)`：只要存在远端应用操作或列表变更（即使不含 `currentIslandId`），立即调用 `engine.listIslands()` 刷新 Hub 列表（新创小岛即时出现）；
  2. 当 `report.affectedIslandIds` 包含 `currentIslandId` 时：若 `isUserInteracting == true`，置 `pendingSyncRefresh = true`，并在 [`IslandStore.endGestureInteraction()`](../apple/HolmKit/Sources/HolmKit/State/IslandStore.swift#L117-L119) 与 [`setInputFocused(_:)`](../apple/HolmKit/Sources/HolmKit/State/IslandStore.swift#L121-L127) 状态归零时自动触发消费；
  3. 刷新时 `reloadCurrentIsland()` 同步遍历 `navigationPath` 更新所有 `pushedArenas[destination.id]`，并若 `presentedSheet != nil` 同步刷新 `sheetArena`（若目标子视图在新版 IR 中已被移除，安全清理导航栈/Sheet 并弹出轻提示）；
  4. `FormDraftStore` 仅补新增字段 `default`，已有草稿输入与 `.id(node.renderId)` 滚动位置 100% 保持。
- **扫码视图跨平台隔离（修补 P2-4）**：`SyncQrScannerView` 必须整体包裹 `#if os(iOS)` 并在运行期判定 `DataScannerViewController.isSupported && DataScannerViewController.isAvailable`；macOS 与不支持设备使用 12 词/Base32 粘贴或图片 `CIDetector` 二维码解析。

---

## 4. 多平台 iOS 18+ / macOS 15+ 真机 Xcode 工程方案

### 4.1 零外部依赖 Xcode 工程与防签名泄漏结构（修补 P0-3 / P1-3）

本机实测未预装 `xcodegen`，因此采用 **Xcode 16+ / 26 原生 `PBXFileSystemSynchronizedRootGroup`（`objectVersion = 77`）** 直接提交可编译的 `apple/Holm.xcodeproj/project.pbxproj`，同时提供零外部依赖（仅用系统自带 `python3`）的 `scripts/gen_xcodeproj.py` 校验/再生脚本与参考规范 `apple/project.yml`：

```text
apple/
├── Package.swift                             # 保持 SwiftPM CLI 编译与单测入口
├── project.yml                               # 参考工程规格（若本机装有 xcodegen 可同步校验）
├── Holm.xcodeproj/
│   └── project.pbxproj                       # 提交入库！objectVersion = 77 + PBXFileSystemSynchronizedRootGroup
├── Config/
│   ├── Base.xcconfig                         # 含默认 HOLM_BUNDLE_ID_PREFIX = dev.holm 与 #include? "LocalSigning.xcconfig"
│   ├── LocalSigning.xcconfig.example         # 开源模板（DEVELOPMENT_TEAM 留空）
│   └── LocalSigning.xcconfig                 # gitignored！本地覆盖 DEVELOPMENT_TEAM 与个人 Bundle 前缀
├── Frameworks/
│   └── HolmCore.xcframework                  # gitignored，scripts/build-xcframework.sh 产出三架构静态库
└── HolmApp/
    ├── Shared/
    ├── iOS/
    ├── macOS/
    └── Resources/
        ├── AppIcon.icns                      # macOS 图标（在同步组内按 macOS filter 生效，iOS 排除）
        ├── Info.plist                        # 在同步组 exceptions 中显式排除出 Copy Bundle Resources，仅由 INFOPLIST_FILE 使用
        └── Assets.xcassets/
            ├── Contents.json
            └── AppIcon.appiconset/
                ├── Contents.json             # iOS 单尺寸 1024x1024 Universal
                └── AppIcon-1024.png          # 严格 24-bit RGB 无透明通道 1024x1024 iOS 图标
```

#### `apple/Config/Base.xcconfig`（消除缺失 `LocalSigning.xcconfig` 报错）

```xcconfig
SWIFT_VERSION = 6.0
SWIFT_STRICT_CONCURRENCY = complete
SWIFT_TREAT_WARNINGS_AS_ERRORS = YES
IPHONEOS_DEPLOYMENT_TARGET = 18.0
MACOSX_DEPLOYMENT_TARGET = 15.0
MARKETING_VERSION = 0.1.0
CURRENT_PROJECT_VERSION = 1
PRODUCT_NAME = Holm
HOLM_BUNDLE_ID_PREFIX = dev.holm
PRODUCT_BUNDLE_IDENTIFIER = $(HOLM_BUNDLE_ID_PREFIX).app
DEVELOPMENT_TEAM =
CODE_SIGN_STYLE = Automatic
SUPPORTED_PLATFORMS = iphoneos iphonesimulator macosx
SUPPORTS_MACCATALYST = NO
TARGETED_DEVICE_FAMILY = 1,2
ENABLE_USER_SCRIPT_SANDBOXING = YES
GENERATE_INFOPLIST_FILE = NO
INFOPLIST_FILE = HolmApp/Resources/Info.plist
ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon

// 若开发者本地存在 gitignored 的 LocalSigning.xcconfig，则安全覆盖上方默认值；不存在时零报错！
#include? "LocalSigning.xcconfig"
```

#### 四大真机构建关键点

1. **静态库 `HolmCore.xcframework` 零 Embed 踩坑**：`Holm` Target 直接引用本地 SwiftPM Package `HolmKit`（内含 `.binaryTarget` `HolmCoreBinary`），Xcode 自动作为 link-only 静态库链接，绝不执行动态 Framework Embed & CodeSign。
2. **`Resources` 排除冲突**：在 `PBXFileSystemSynchronizedBuildFileExceptionSet` 中把 `Info.plist` 从 `HolmApp/Resources` 的 Copy Bundle Resources 排除（避免重复打包警告/错误），并将 `AppIcon.icns` 标记为仅 macOS 平台过滤（`platformFilter = macos`）。
3. **iOS 现代全屏与权限描述**：`apple/HolmApp/Resources/Info.plist` 包含 `<key>UILaunchScreen</key><dict/>`（消除上下黑边）、`<key>NSAllowsLocalNetworking</key><true/>`、`<key>NSCameraUsageDescription</key>`（二维码扫码）、`<key>NSLocalNetworkUsageDescription</key>`。
4. **3 种子岛资源包路径一致**：SwiftPM 自动将 `HolmKit_HolmKit.bundle` 拷入 iOS `Holm.app/` 与 macOS `Holm.app/Contents/Resources/`，[`HolmSeedLoader.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/HolmSeedLoader.swift#L16-L32) 双端直通。

---

### 4.2 iOS 24-bit 无透明通道 App Icon 自动生成（修补 P1-8）

扩展 [`scripts/generate-app-icon.sh`](../scripts/generate-app-icon.sh) 新增 `--ios-appiconset <dir>`（默认输出至 `apple/HolmApp/Resources/Assets.xcassets/AppIcon.appiconset`）：
- **macOS 路径**：保持现行带圆角 `rx="28"` 透明留白 10-size 渲染与 `AppIcon.icns` 打包；
- **iOS 路径（零透明通道、全铺满无黑边）**：
  1. 在渲染 HTML 前对读入的 `docs/assets/holm-icon.svg` 做精准替换：移除带圆角的外框 `<rect x="4" y="4" width="120" height="120" rx="28" .../>` 与外框高光描边 `<rect x="4.75" ... stroke="url(#borderGlow)"/>`，在最底层插入铺满全画布的无圆角渐变背景 `<rect x="0" y="0" width="128" height="128" fill="url(#bgGrad)"/>`，并设置 `<svg viewBox="4 4 120 120">`（把内部内容等比铺满 1024×1024 画布而不露四角底色）；
  2. 在内置 Swift 脚本中不使用不支持无 alpha 的 `NSGraphicsContext` 直接绘制，而是将 `WKWebView` 快照转入 **`CGContext`**（`CGColorSpaceCreateDeviceRGB()`、`CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.noneSkipLast.rawValue`）并以 `#0B1926` 预先垫底绘制，随后通过 `ImageIO` (`CGImageDestinationCreateWithURL` + `UTType.png.identifier`) 写出严格不含 Alpha 通道的 **24-bit RGB `AppIcon-1024.png`**；
  3. 生成后用 `sips -g pixelWidth`、`sips -g pixelHeight`、`sips -g hasAlpha` 强制断言 `1024`、`1024`、`no`。

---

### 4.3 `scripts/setup-ios-project.sh`、`scripts/check.sh` 与真机部署手册

#### `scripts/setup-ios-project.sh`（零外部依赖默认通过）

1. 检查工具链：`cargo`、`rustup`、三个 Apple Rust target、`swift`、`xcodebuild`、`python3`（**不强检查 `xcodegen`**）；
2. 若 `HolmCore.xcframework` / `holm_ffi.swift` 缺失或传 `--rebuild-rust`，执行 `./scripts/build-xcframework.sh`；
3. 若 `AppIcon-1024.png` 缺失或传 `--regen-icons`，执行 `./scripts/generate-app-icon.sh`；
4. 若 `apple/Holm.xcodeproj/project.pbxproj` 缺失或传 `--regen-xcodeproj`：优先使用 `xcodegen`（若已安装），否则运行纯标准库 `python3 scripts/gen_xcodeproj.py` 生成；
5. 若未存在 `apple/Config/LocalSigning.xcconfig`，按需仅在传 `--team` / `--bundle-prefix` 时生成该 gitignored 本地覆盖文件；不传时 `Base.xcconfig` 已自带完整默认值，直接可编译模拟器；
6. 打印真机连接与 `⌘R` 运行指引。

#### `scripts/check.sh` 新增校验项

1. **个人签名泄漏护栏**：断言 `apple/Config/LocalSigning.xcconfig` 未被 git 跟踪；
2. **iOS App Icon 校验**：断言 `AppIcon-1024.png` 存在、分辨率 `1024x1024` 且 `hasAlpha == no`；
3. **iOS Simulator 全工程编译校验**：
   ```bash
   xcodebuild -project "$ROOT_DIR/apple/Holm.xcodeproj" \
     -scheme Holm \
     -destination 'generic/platform=iOS Simulator' \
     CODE_SIGNING_ALLOWED=NO \
     build
   ```

---

## 5. 无依赖环并行 Workstream 拆解（修补 P1-5 编译解耦）

```mermaid
flowchart LR
    Freeze["前置冻结\nUniFFI 签名 & SQLite v2 DDL & HolmSyncEngineClient 协议"] --> WSA
    Freeze --> WSB
    Freeze --> WSC
    WSA["WS-A: Rust 同步内核\nholm-storage + holm-sync + holm-ffi"] --> Integrate
    WSB["WS-B: Swift 同步栈 & UI\nProtocol + Transports + Coordinator + UI + Mock 单测"] --> Integrate
    WSC["WS-C: iOS 多平台工程\npbxproj/gen_xcodeproj.py + Base.xcconfig + Icon + setup/check"] --> Integrate
    Integrate["Integrate 汇合阶段\nbuild-xcframework.sh -> 接通 LiveHolmEngineClient+Sync & HolmAppModel -> check.sh 全绿"]
```

| 阶段 / Workstream | 独占文件范围（严禁跨区冲突） | 核心交付与编译独立性保障 |
| --- | --- | --- |
| **WS-A（Rust 同步内核 & FFI）** | `Cargo.toml`、`crates/holm-storage/**`、`crates/holm-sync/**`、`crates/holm-ffi/**` | Migration v2 DDL、确定性种子 `rev_id`、`update_record` `created_at`+`is_create`、`seed_clock_from_db` 扩表、`holm-sync` 盲化加密/不动点重放/DAG 祖先合并/Gate 2+3 校验、`holm-ffi` 导出与 Rust 双库互同步全套单测 |
| **WS-B（Swift 同步与 UI）** | `apple/HolmKit/Sources/HolmKit/Sync/**`、`apple/HolmKit/Sources/HolmKit/State/IslandStore.swift`、`apple/HolmKit/Sources/HolmKit/Shaper/TimeMachineView.swift`、`apple/HolmApp/Shared/IslandDetailContainer.swift`、`apple/HolmKit/Tests/HolmKitTests/**` | 独立 `HolmSyncEngineClient` 协议、Folder/WebDAV/S3 Transports、`SyncCoordinator`、`IslandStore` 热更新与分叉告警、`TimeMachineView` 分叉展示、`#if os(iOS)` 扫码与 Mock 全绿单测（**并行期不触碰 `LiveHolmEngineClient.swift`，零等待 `holm_ffi.swift`**） |
| **WS-C（iOS 多平台工程与脚本）** | `.gitignore`、`apple/project.yml`、`apple/Holm.xcodeproj/project.pbxproj`、`apple/Config/**`、`apple/HolmApp/Resources/**`、`scripts/gen_xcodeproj.py`、`scripts/generate-app-icon.sh`、`scripts/setup-ios-project.sh`、`scripts/check.sh` | 零 `xcodegen` 依赖的原生 `PBXFileSystemSynchronizedRootGroup` 工程、`#include?` 签名隔离、`24-bit` 无透明 `AppIcon-1024.png`、脚本与 `xcodebuild` 校验（不修改 `.swift` 业务代码） |
| **Integrate（汇合联调）** | `apple/HolmKit/Sources/HolmKit/Bridge/LiveHolmEngineClient.swift`、`LiveHolmEngineClient+Sync.swift`、`apple/HolmApp/Shared/HolmApp.swift`、`HolmHubView.swift`、`iOS/HolmIOSRootView.swift`、`macOS/HolmMacRootView.swift`、`apple/Frameworks/HolmCore.xcframework` | 执行 `./scripts/build-xcframework.sh` 生成最新绑定 → 接通 `LiveHolmEngineClient` 与 `HolmAppModel`（先 `SecretStore` 读 `device_id` 再开库）→ `./scripts/check.sh` 全绿与真机互同步验收 |

---

## 6. 完整测试与验收矩阵（含 P2-5 全部回归场景）

| 类别 | 用例 ID | 场景与输入 | 期望断言 / 验收标准 | 归属层 |
| --- | --- | --- | --- | --- |
| **密码学与盲化路由** | **T-CRYPTO-01** | 12 词 BIP39 助记词生成与二次导入；71 字符 `HLMK1-...` Base32 错 1 字符；`holm://pair/v1` URI 解析 | 两台设备派生 32-byte `MasterKey` 比特级一致；错字 Base32 被 CRC-16/CCITT-FALSE 立即拦截 | `holm-sync` (`cargo test`) |
| **密码学与盲化路由** | **T-CRYPTO-02** | 检查 `.holmblob` 二进制明文外层头；篡改密文/AAD（`island_tag`/`device_id`/`seq`）；解压 > 8 MiB 压缩炸弹；错 `MasterKey` | 外层字节序列**绝不含明文 `island_id` 或 `codec`**；篡改报 `AuthenticationFailed`；炸弹受限截断报 `CorruptPayload`；错密钥快速命中 `KeyFingerprintMismatch` | `holm-sync` (`cargo test`) |
| **乱序补全与并发字段** | **T-MERGE-01** | **回归 P0-1**：`update_record(R1, is_create=false)` 先于 `insert_record(R1, is_create=true)` 跨批乱序到达；随后 Mac 改 `R1.category`、iPhone 离线改 `R1.amount` | 先到的 `update_record` 安全暂存 `sync_pending_ops(missing_base_record)`，待 `insert_record` 到达同一事务不动点重放后合并出完整 `R1`（`created_at` 与字段齐全）；双端并发改不同字段无损合并且重算 `idx_*` | `holm-sync` (`cargo test`) |
| **冷启动种子零假分叉** | **T-SEED-01** | **回归 P0-2**：Mac 安装 3 种子岛后通过 Shaper 将 `caffeine_tracker` 演化至 `rev_mac_2`；iPhone 空白首次安装 3 种子岛（生成本地 `seed_rev`）后配对互同步 | 双方初始种子共享确定性 `rev_id` 与 `"0000000000000000-0000-seed"`，**零假分叉**；Mac 保持 `rev_mac_2`，iPhone 平滑 Fast-Forward 至 `rev_mac_2` | `holm-sync` / `holm-ffi` (`cargo test`) |
| **墓碑复活防护** | **T-TOMB-01** | 先收到 `record_delete(R2, T_del)` 再收到滞后 `record_upsert(R2, T_old)`；或收到离线并发编辑 `record_upsert(R2, T_edit > T_del)` | 首次删除写入带 `deleted_hlc` 的墓碑行；滞后与并发 `record_upsert` 均**绝不清除 `deleted_at`**（零死灰复燃） | `holm-sync` (`cargo test`) |
| **Revision 闸门与并发收敛** | **T-REV-01** | **回归 P0-4**：iPhone 离线写含 `"手冲"` 记录 `R_ios`，Mac 先删 `"手冲"` 推 `rev_2`；随后 Mac 发兼容修补版 `rev_3`；另测试含 `rollback_target_rev_id` 的合法回滚 | `rev_2` 在 iPhone 被 Gate 3 隔离（`quarantined`）且 `A` 端收到 `schema_record_conflicts` 告警；`rev_3` 到达 iPhone 后走 DAG 祖先快进自动解封 `rev_2` 为 `resolved` 并重算 `backfill_index_slots`；合法回滚按 `validate_rollback` 口径在远端顺利通过 | `holm-sync` (`cargo test`) |
| **Revision 分叉保留** | **T-REV-02** | Mac 与 iPhone 离线同时基于 `rev_1` 改版生成 `rev_2a` 与 `rev_2b` 后互同步，随后在一端 Time Machine 切换到保留分支 | 两版均无损入 `revisions` 且按 `(hlc_ts, rev_id)` 选出全局一致 Head 并重算索引；败方进入 `revision_branches(active_fork)`，Time Machine 切换后双端再收敛至 `rev_3` | `holm-sync` (`cargo test`) |
| **双库端到端 & 基线重推** | **T-E2E-RS-01** | 双独立 `HolmStorage`（`dev_mac`, `dev_ios`）3 种子岛并发操作，打乱/重复投递；随后在仅含拉取数据的 `dev_ios` 上调 `sync_synthesize_full_oplog_baseline` 推往第三库 `dev_ipad` | `dev_mac` 与 `dev_ios` `export_island_json` 业务状态 100% 一致且二次 `sync_prepare_push` 为空（零回环）；`dev_ipad` 从合成基线完整还原全量历史与数据 | `holm-ffi` / `holm-sync` (`cargo test`) |
| **Swift 传输层与安全边界** | **T-SW-TRANS-01** | **回归 P2-2/P2-3**：`FolderSyncTransport` 拒绝 `../evil.holmblob` 等路径穿越与 `.icloud` 占位唤醒；`WebDavSyncTransport` 解析无 `displayname` `PROPFIND` 与逐级 `MKCOL`；`S3SyncTransport` 含 `+`/`/`/`=` 的 `continuation-token` SigV4 签名 | 非法文件名被同步拦截；`.icloud` 触发 `startDownloadingUbiquitousItem`；WebDAV 正确回退解析 `href` 末段；S3 翻页 SigV4 签名匹配标准向量；`NSFileCoordinator` 在异步重负载下不阻塞 Swift 协作线程池 | `HolmKitTests` (`swift test`) |
| **热更新与草稿保留** | **T-SW-HOT-01** | `IslandStore` 在导航子页 `pushedArenas`、表单 `sheetArena`（`FormDraftStore` 含未提交文本）与搜索词过滤下接收远端新增字段 Revision 与全新第 4 座岛 | 新岛立即出现于 `islands`；正在编辑的 `FormDraftStore` 草稿与手势冻结期 `pendingSyncRefresh` 完好保留，子页与 Sheet 同步热更新 | `HolmKitTests` (`swift test`) |
| **零依赖 iOS 编译** | **T-IOS-BUILD-01** | **回归 P0-3/P1-3/P1-8**：在**无 `xcodegen`、无 `LocalSigning.xcconfig`** 的纯净环境运行 `./scripts/setup-ios-project.sh` 与 `./scripts/check.sh` | `LocalSigning.xcconfig` 未被跟踪；`AppIcon-1024.png` 为 `1024x1024` 且 `hasAlpha=no`；`xcodebuild -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build` 零告警全绿 | CI / `scripts/check.sh` |
| **真机闭环狗粮** | **T-DEVICE-E2E** | iPhone 真机（免费个人 Apple ID 签名）+ Mac，同一 `iCloud Drive/HolmSync` 目录 + 扫码配对 | 两端 3 种子岛（咖啡因/记账/习惯）记录与 Shaper 改版跨端秒级同步成功，零闪退 | 真机手工验收 |
