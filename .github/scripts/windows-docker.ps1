# A Linux Docker for Windows CI, as Docker Desktop would give: see
# docker-shim.rs. Puts its docker.exe where later steps find it first.
$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = 1
$distro = 'Ubuntu-24.04'
wsl --install --no-launch -d $distro --web-download
wsl -d $distro -u root -- uname -a
if ($LASTEXITCODE) { throw 'no Linux under WSL 2 here' }
wsl -d $distro -u root -- sh -c 'apt-get update -q >/dev/null && DEBIAN_FRONTEND=noninteractive apt-get install -qy docker.io >/dev/null 2>&1; dockerd --version'
# Its window keeps the Linux running.
Start-Process -WindowStyle Hidden wsl -ArgumentList '-d', $distro, '-u', 'root', '--', 'sh', '-c', '"systemctl stop docker docker.socket; exec dockerd -H unix:///var/run/docker.sock -H tcp://127.0.0.1:2375 --tls=false >/var/log/dockerd.log 2>&1"'

$bin = "$env:RUNNER_TEMP\docker-shim"
New-Item -ItemType Directory -Force $bin | Out-Null
$real = (Get-Command docker -ErrorAction SilentlyContinue).Source
if (-not $real) {
  # Windows on ARM has none; x64 programs run there.
  curl.exe -fsSLo "$env:RUNNER_TEMP\docker.zip" https://download.docker.com/win/static/stable/x86_64/docker-28.5.2.zip
  Expand-Archive "$env:RUNNER_TEMP\docker.zip" "$env:RUNNER_TEMP\docker-cli"
  $real = "$env:RUNNER_TEMP\docker-cli\docker\docker.exe"
}
# The machine's own is in system32, which programs search before the PATH.
if ($real -like "$env:SystemRoot\*") {
  Copy-Item $real "$env:RUNNER_TEMP\real-docker.exe"
  $bin = Split-Path $real
  $real = "$env:RUNNER_TEMP\real-docker.exe"
}
$env:REAL_DOCKER = $real
rustc -O .github/scripts/docker-shim.rs -o "$bin\docker.exe"
"REAL_DOCKER=$real" >> $env:GITHUB_ENV
# First on the PATH, system32 would hide Git's bash behind WSL's.
if ($bin -like "$env:RUNNER_TEMP*") { $bin >> $env:GITHUB_PATH }
foreach ($i in 1..60) {
  & "$bin\docker.exe" version --format '{{.Server.Os}}/{{.Server.Arch}} {{.Server.Version}}'
  if (-not $LASTEXITCODE) { exit 0 }
  Start-Sleep 2
}
wsl -d $distro -u root -- cat /var/log/dockerd.log
throw 'dockerd did not start'
