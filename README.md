# CPU Control

一款面向 Windows 的轻量级 CPU 频率调节与系统托盘监控工具，使用 Rust 编写。

包含两个可执行程序：

- **CPU Control**（`cpu_control_rs.exe`）：通过修改当前电源计划的「处理器性能」设置来限制 CPU 最大 / 最小频率，支持一键预设、实时频率与使用率显示、首选显卡设置。
- **CPU Monitor**（`cpu_monitor.exe`）：常驻系统托盘，实时显示 CPU 温度与内存占用百分比，双击图标可释放内存。

## 功能特性

### CPU Control

- 调节「最大处理器状态」与「最小处理器状态」（0–100%），实时换算并显示实际最大频率与当前频率
- 四档预设：节能（0/50%）、平衡（5/80%）、性能（10/100%）、极致（100/100%）
- 最大状态低于 100% 时自动临时禁用「处理器性能提升（睿频）」以确保频率上限生效，恢复 100% 时还原原始设置
- 显示 CPU 型号、核心 / 线程数、基础频率、当前 CPU 使用率
- 列出独立显卡与核显，可将指定显卡设为系统首选显卡
- 显示当前电源计划，界面为中文

### CPU Monitor

- 托盘图标直接绘制 CPU 温度与内存占用百分比，随系统深浅色主题自动适配
- 温度来源（按优先级自动尝试）：LibreHardwareMonitor WMI → `MSAcpi_ThermalZoneTemperature` → 部分微星（MSI）主板的 EC 寄存器
- 右键菜单退出；双击图标清理工作集内存并刷新显示
- 随附的 `setup_shortcut.ps1` 可创建桌面 / 开始菜单快捷方式，并注册登录时以最高权限自启的计划任务（CPU Monitor）

## 界面预览

### CPU Control 主界面

![CPU Control 主界面](docs/gui.png)

### CPU Monitor 托盘温度显示

![CPU Monitor 托盘温度](docs/tray.png)

| CPU Control | CPU Monitor |
|:---:|:---:|
| ![CPU Control 图标](docs/cpu-control-icon.png) | ![CPU Monitor 图标](docs/cpu-monitor-icon.png) |

## 系统要求

- Windows 10 / 11 x64
- 两个程序修改电源计划、读取温度与释放内存均需要管理员权限，启动时会弹出 UAC 提权
- 温度显示依赖硬件传感器：如未安装 LibreHardwareMonitor 且机型不支持其他来源，托盘温度显示为 `--`

## 下载使用

前往 [Releases](https://github.com/Xeavil/cpu-control/releases/latest) 页面下载最新的 Windows 压缩包（`cpu-control-vX.Y.Z-win64.zip`），解压后即可使用；也可以按下文从源码构建。

国内用户如 GitHub Releases 下载较慢，可使用 Gitee 镜像：

- 仓库：<https://gitee.com/xeavil/cpu-control>
- 安装包：<https://gitee.com/xeavil/cpu-control/raw/master/cpu-control-v0.1.0-win64.zip>

1. 将 `cpu_control_rs.exe`、`cpu_monitor.exe`、`app.ico`、`cpu_monitor.ico`、`setup_shortcut.ps1` 放在同一目录
2. 以管理员身份运行 `setup_shortcut.ps1`，创建快捷方式并注册 CPU Monitor 开机自启（可选）
3. 启动 `cpu_control_rs.exe` 调节频率，设置完成后可直接关闭窗口；设置会保存在当前电源计划中

## 从源码构建

### 前置条件

- Rust 稳定版工具链（项目使用 edition 2024，需要 Rust 1.85+）
- Windows GNU 工具链（`x86_64-pc-windows-gnu`）及 MSYS2 / MinGW-w64 提供的链接器与 `windres`（用于把图标嵌入 exe）
- `windres` 查找顺序：环境变量 `WINDRES` 指定的路径 → `PATH` 中的 `x86_64-w64-mingw32-windres` / `windres` → 常见安装目录（`C:\msys64\ucrt64\bin`、`C:\msys64\mingw64\bin`、`C:\mingw64\bin`）。找不到 `windres` 时构建仍可完成，但 exe 不带图标

### 构建命令

```powershell
cd rust
cargo build --release
```

产物位于：

- `rust/target/release/cpu_control_rs.exe`
- `rust/target/release/cpu_monitor.exe`

将两个 exe 复制到仓库根目录（与 `app.ico`、`cpu_monitor.ico`、`setup_shortcut.ps1` 同级）后即可运行安装脚本：

```powershell
Copy-Item rust\target\release\cpu_control_rs.exe, rust\target\release\cpu_monitor.exe .
.\setup_shortcut.ps1
```

图标文件 `app.ico`、`cpu_monitor.ico` 已随仓库提供；如需重新生成，可运行 `create_icons.ps1`。

## 目录结构

```
.
├── rust/                    # Cargo 工作区
│   ├── common/              # 公共代码：日志、图标加载
│   ├── cpu-control/         # 频率调节 GUI（eframe / egui）
│   └── cpu-monitor/         # 托盘监控程序
├── app.ico                  # CPU Control 图标
├── cpu_monitor.ico          # CPU Monitor 图标
├── create_icons.ps1         # 图标生成脚本
├── setup_shortcut.ps1       # 快捷方式与开机自启安装脚本
├── LICENSE                  # MIT 许可证
└── README.md
```

## 注意事项

- CPU Control 直接修改当前电源计划的处理器性能参数，属于系统级设置，请自行评估风险
- 程序会在 exe 同目录写入 `cpu_control_rs.log` / `cpu_monitor.log` 运行日志
- CPU Monitor 释放内存时会遍历并清理其他进程的工作集，需要以管理员身份运行
- 本软件按「现状」提供，不附带任何明示或暗示的担保，详见 [LICENSE](LICENSE)

## 许可证

本项目基于 [MIT License](LICENSE) 开源。
