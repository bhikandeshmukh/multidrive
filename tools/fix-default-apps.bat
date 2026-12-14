@echo off
rem MultiDrive: undo the folder / Win+E / archive / Open-Save dialog takeover
rem left by MultiDrive Explorer (0.5.0 - 0.5.1). Current user only, no admin.
rem Only entries that point at multidrive-explorer are removed.
title MultiDrive - restore default apps
taskkill /f /im multidrive-explorer.exe >nul 2>&1
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$c='HKCU:\Software\Classes';" ^
  "function V($p){ try { (Get-ItemProperty -LiteralPath \"$c\$p\" -ErrorAction Stop).'(default)' } catch { '' } }" ^
  "function Ours($p){ (V $p) -like '*multidrive-explorer*' }" ^
  "$winE='CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}';" ^
  "foreach($pair in @(@('Folder\shell\open\command','Folder\shell\open'),@('Folder\shell\explore\command','Folder\shell\explore'),@(\"$winE\shell\opennewwindow\command\",$winE))){ if(Ours $pair[0]){ Remove-Item -LiteralPath \"$c\$($pair[1])\" -Recurse -Force; Write-Host ('removed ' + $pair[1]) } }" ^
  "if(Ours 'Directory\shell\open\command'){ $b='HKCU:\Software\rustyfiles\FolderHandlerBackup'; $open=''; $def='';" ^
  "  if(Test-Path $b){ $bk=Get-ItemProperty $b; $open=$bk.OpenCommand; $def=$bk.ShellDefault }" ^
  "  if([string]::IsNullOrEmpty($open)){ Remove-Item -LiteralPath \"$c\Directory\shell\open\" -Recurse -Force } else { Set-Item -LiteralPath \"$c\Directory\shell\open\command\" -Value $open; Remove-ItemProperty -LiteralPath \"$c\Directory\shell\open\command\" -Name DelegateExecute -ErrorAction SilentlyContinue }" ^
  "  if([string]::IsNullOrEmpty($def)){ Remove-ItemProperty -LiteralPath \"$c\Directory\shell\" -Name '(default)' -ErrorAction SilentlyContinue } else { Set-Item -LiteralPath \"$c\Directory\shell\" -Value $def }" ^
  "  Remove-Item $b -Recurse -Force -ErrorAction SilentlyContinue; Write-Host 'restored Directory\shell\open' }" ^
  "foreach($id in @('{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}','{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}')){ $d=V \"CLSID\$id\InprocServer32\"; if($d -like '*multidrive*rustyfiles_dialog.dll'){ Remove-Item -LiteralPath \"$c\CLSID\$id\" -Recurse -Force; Write-Host 'restored Open/Save dialog' } }" ^
  "if(Ours 'rustyfiles.Archive\shell\open\command'){ Remove-Item -LiteralPath \"$c\rustyfiles.Archive\" -Recurse -Force;" ^
  "  foreach($e in '.zip','.7z','.rar','.tar','.tgz','.txz','.tzst','.tbz2','.tbz'){ Remove-ItemProperty -LiteralPath \"$c\$e\OpenWithProgids\" -Name 'rustyfiles.Archive' -ErrorAction SilentlyContinue }" ^
  "  Remove-ItemProperty -LiteralPath 'HKCU:\Software\RegisteredApplications' -Name 'rustyfiles' -ErrorAction SilentlyContinue; Remove-Item 'HKCU:\Software\rustyfiles\Capabilities' -Recurse -Force -ErrorAction SilentlyContinue; Write-Host 'removed archive registration' }"
del /q "%LOCALAPPDATA%\Programs\MultiDrive\multidrive-explorer.exe" >nul 2>&1
del /q "%APPDATA%\Microsoft\Windows\Start Menu\Programs\MultiDrive Explorer.lnk" >nul 2>&1
rem Restart Explorer so the change takes effect at once.
taskkill /f /im explorer.exe >nul 2>&1
start explorer.exe
echo.
echo Done. Folders and files open with Windows again.
pause
