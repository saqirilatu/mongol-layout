# 发布流程

## 版本号

| 改动 | 版本 | `mongol_version()` |
|---|---|---|
| 只修 bug、只改内部实现 | patch（0.1.0 → 0.1.1） | 不变 |
| 新增导出函数 / JSON 新增字段 | minor（0.1 → 0.2） | 不变 |
| 删函数、改参数顺序/类型、改 JSON 字段含义 | minor（`0.x` 阶段）或 major（`1.0` 起） | +1 |

`Cargo.toml` 的 `version` 是包版本；`mongol_version()` 是 **ABI 级别**，两者不是一个东西。头文件里的 `MONGOL_LAYOUT_ABI` 必须和 `src/ffi.rs` 的 `mongol_version()` 同步改。

## 发布物命名

对齐 [mongol-convert](https://github.com/Satsrag/mongol-convert) 的约定：`C ABI` 包统一叫 `mongol-layout-c-<平台>.zip`。

| 平台 | 资产名 | 内容 |
|---|---|---|
| Windows x86_64 | `mongol-layout-c-windows-x86_64.zip` | `mongol_layout_x64.dll`、`mongol_layout_x64.dll.lib`、`mongol_layout.lib`、`mongol_layout.h`、`README.md`、`LICENSE`、`NOTICE` |
| Windows i686 | `mongol-layout-c-windows-i686.zip` | 同上，文件名换 `_x86` |
| Linux x86_64 | `mongol-layout-c-linux-x86_64.zip` | `libmongol_layout.so`、`mongol_layout.h`、文档 |
| Linux aarch64 | `mongol-layout-c-linux-aarch64.zip` | 同上 |
| macOS x86_64 / arm64 | 暂不发布 | 需要时在 macOS 上跑 `bash tools/package-kernel.sh <版本>` 自行打包 |

Windows 包里的 DLL 故意带 `_x64` / `_x86` 后缀：两个架构的库经常被放在同一个程序目录里，同名会互相覆盖。导入库名字跟随 DLL（`mongol_layout_x64.dll.lib` 是 MSVC 给 `mongol_layout_x64.dll` 生成的导入库）。

## 本地打包

Windows（需要 MSVC 生成工具）：

```powershell
# 只打 64 位
.\tools\package-kernel.ps1 -Version 0.1.0

# 同时打 32 位
.\tools\package-kernel.ps1 -Version 0.1.0 -X86
```

Linux / macOS：

```sh
./tools/package-kernel.sh 0.1.0
```

脚本做的事：`cargo build --release` → 建 `tools/out/mongol-layout-c-<平台>/` → 拷库、头文件、LICENSE/NOTICE/README → 打 zip → 打印每个产物的 SHA256。发布前逐项核对：

1. `cargo test`（纯逻辑，不需要字体）；
2. `cargo clippy --all-targets`（必须零 error；当前有 12 条风格类 warning，未强制清零）；
3. `dumpbin /exports mongol_layout_x64.dll`（Windows）或 `nm -D --defined-only libmongol_layout.so`（Linux）确认 17 个 `mongol_*` 都在；
4. `mongol_version()` 与头文件 `MONGOL_LAYOUT_ABI` 一致；
5. 用真实的蒙古文字体跑一遍 `cargo run --example probe`，竖排/横排都能出字。

## 首次发布到 GitHub

仓库地址：<https://github.com/saqirilatu/mongol-layout>（`Cargo.toml` 的 `repository` 与 README 徽章都已按这个填好）。

```sh
git init -b main
git add .
git commit -m "mongol-layout 0.1.0：传统蒙古文排版内核首个开源版本"
git remote add origin https://github.com/saqirilatu/mongol-layout.git
git push -u origin main
git tag v0.1.0
git push origin v0.1.0
```

`git push` 由 Git Credential Manager 弹窗登录（或提前配好 PAT），密码不要写进 URL。推上去之后，tag 会触发 `release.yml` 自动出四个平台的 zip（Windows x64/i686、Linux x86_64/aarch64）；macOS 暂不由 CI 发布，需要时在 macOS 本机跑 `bash tools/package-kernel.sh <版本>`。

## 发版

```sh
git tag v0.1.0
git push origin v0.1.0
```

推送 tag 后 `.github/workflows/release.yml` 会在各平台原生 runner 上编译、打包、创建 GitHub Release 并上传六个 zip。CI 只做编译和 `cargo test`，不跑字体相关的渲染测试（仓库不带字体）。

> Windows 的 `cargo build` 必须有 MSVC 链接器。GitHub 的 `windows-latest` runner 自带 VS 生成工具，本地没有的话只能靠 CI 出 DLL。Linux/macOS 交叉编译不建议：`cdylib` 的链接器配置比静态库麻烦得多，用对应平台的原生 runner 更省事。

## 手动核对（发版后）

```powershell
Get-FileHash .\tools\out\mongol-layout-c-windows-x86_64.zip -Algorithm SHA256
```

把 SHA256 贴到 Release 说明里。宿主项目升级内核时先比对 ABI 级别，再比对 SHA256。
