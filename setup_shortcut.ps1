# CPU Control / CPU Monitor 快捷方式安装脚本
# 右键以 PowerShell 运行，会在桌面和开始菜单创建快捷方式

$scriptDir  = Split-Path -Parent $MyInvocation.MyCommand.Path
$iconPath   = Join-Path $scriptDir "app.ico"
$controlExe = Join-Path $scriptDir "cpu_control_rs.exe"
$monitorExe = Join-Path $scriptDir "cpu_monitor.exe"
$shortcutDir = [Environment]::GetFolderPath("Desktop")

if (-not (Test-Path $iconPath)) {
    Write-Host "错误: 未找到 app.ico" -ForegroundColor Red
    exit 1
}
if (-not (Test-Path $controlExe)) {
    Write-Host "错误: 未找到 cpu_control_rs.exe，请先执行 cargo build --release 并复制到本目录" -ForegroundColor Red
    exit 1
}

$shell = New-Object -ComObject WScript.Shell

function Set-Shortcut($linkPath, $targetExe, $description) {
    $shortcut = $shell.CreateShortcut($linkPath)
    $shortcut.TargetPath = $targetExe
    $shortcut.WorkingDirectory = $scriptDir
    $shortcut.Description = $description
    $shortcut.IconLocation = "$targetExe,0"
    $shortcut.Save()
}

# 桌面快捷方式
$desktopControl = Join-Path $shortcutDir "CPU Control.lnk"
Set-Shortcut $desktopControl $controlExe "CPU Control - 处理器频率设置工具"
Write-Host "已创建桌面快捷方式: $desktopControl" -ForegroundColor Green

if (Test-Path $monitorExe) {
    $desktopMonitor = Join-Path $shortcutDir "CPU Monitor.lnk"
    Set-Shortcut $desktopMonitor $monitorExe "CPU Monitor - 托盘温度/内存监控"
    Write-Host "已创建桌面快捷方式: $desktopMonitor" -ForegroundColor Green
}

# 开始菜单快捷方式
$startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\CPU Control"
if (-not (Test-Path $startMenuDir)) {
    New-Item -ItemType Directory -Path $startMenuDir -Force | Out-Null
}
$startMenuControl = Join-Path $startMenuDir "CPU Control.lnk"
Set-Shortcut $startMenuControl $controlExe "CPU Control - 处理器频率设置工具"
Write-Host "已创建开始菜单快捷方式: $startMenuControl" -ForegroundColor Green

if (Test-Path $monitorExe) {
    $startMenuMonitor = Join-Path $startMenuDir "CPU Monitor.lnk"
    Set-Shortcut $startMenuMonitor $monitorExe "CPU Monitor - 托盘温度/内存监控"
    Write-Host "已创建开始菜单快捷方式: $startMenuMonitor" -ForegroundColor Green
}

Write-Host ""
Write-Host "安装完成！桌面「CPU Control」用于设置频率，设置完可直接关闭；" -ForegroundColor Cyan
Write-Host "「CPU Monitor」常驻系统托盘显示 CPU 温度和内存占用。" -ForegroundColor Cyan

# CPU Monitor 开机自启动（登录时以最高权限运行，避免每次弹 UAC）
if (Test-Path $monitorExe) {
    $currentUser = "$env:USERDOMAIN\$env:USERNAME"
    $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($isAdmin) {
        try {
            $action = New-ScheduledTaskAction -Execute $monitorExe -WorkingDirectory $scriptDir
            $trigger = New-ScheduledTaskTrigger -AtLogOn -User $currentUser
            $principal = New-ScheduledTaskPrincipal -UserId $currentUser -LogonType Interactive -RunLevel Highest
            $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -ExecutionTimeLimit ([TimeSpan]::Zero)
            Register-ScheduledTask -TaskName "CPU Monitor" -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Description "CPU Monitor - 托盘 CPU 温度/内存监控（开机自启，最高权限）" -Force | Out-Null
            Write-Host "已启用开机自启动: 计划任务「CPU Monitor」（登录时自动启动，无 UAC 弹窗）" -ForegroundColor Green
        } catch {
            Write-Host "开机自启动设置失败: $($_.Exception.Message)" -ForegroundColor Red
        }
    } else {
        Write-Host "提示: 需要以管理员身份运行本脚本才能注册 CPU Monitor 开机自启动计划任务。" -ForegroundColor Yellow
    }
}
