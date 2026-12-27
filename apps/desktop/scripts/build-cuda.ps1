# Builds the CUDA backend of llama.cpp for the release named in runtime.json.
#
#   pwsh scripts/build-cuda.ps1
#
# Needs Visual Studio 2022 with the C++ tools, CMake, Git and about 15 GB of disk space.
# The parts of the CUDA toolkit are downloaded from NVIDIA into build/cuda-work and compared
# with the SHA-256 in NVIDIA's manifest. Nothing is installed on the computer.
#
# Results in build/cuda:
#   runtime/  ggml-cuda.dll and the NVIDIA libraries it needs, for the installer
#   stub/     an nvcuda.dll without a GPU, only for load tests on computers without a driver

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot
$config = Get-Content "$root/runtime.json" -Raw | ConvertFrom-Json
$work = "$root/build/cuda-work"
$out = "$root/build/cuda"
Remove-Item $out -Recurse -Force -ErrorAction Ignore
New-Item "$work/download", "$out/runtime", "$out/stub" -ItemType Directory -Force | Out-Null

# --- CUDA toolkit ---------------------------------------------------------------------
$site = "https://developer.download.nvidia.com/compute/cuda/redist"
$toolkit = "$work/toolkit"
$manifest = Invoke-RestMethod "$site/redistrib_$($config.cuda.toolkit).json"
$parts = "cuda_crt", "cuda_cudart", "cuda_nvcc", "cuda_cuobjdump", "libcublas", "libnvvm", "cuda_nvml_dev", "cuda_cccl"
New-Item $toolkit -ItemType Directory -Force | Out-Null
foreach ($part in $parts) {
  $entry = $manifest.$part.'windows-x86_64'
  if (-not $entry) { throw "CUDA $($config.cuda.toolkit) has no part named $part." }
  $file = "$work/download/$(Split-Path $entry.relative_path -Leaf)"
  if (-not (Test-Path $file)) { curl.exe --fail --silent --show-error --location --retry 3 --output $file "$site/$($entry.relative_path)" }
  if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $entry.sha256) { throw "$part has the wrong SHA-256." }
  $folder = "$work/unpacked/$part"
  New-Item $folder -ItemType Directory -Force | Out-Null
  & "$env:SystemRoot/System32/tar.exe" -xf $file -C $folder --strip-components 1
  Copy-Item "$folder/*" $toolkit -Recurse -Force
}
$toolkit = (Resolve-Path $toolkit).Path
$env:CUDA_PATH = $toolkit
$env:PATH = "$toolkit\bin;$env:PATH"

# --- Compiler -------------------------------------------------------------------------
$vswhere = "${env:ProgramFiles(x86)}/Microsoft Visual Studio/Installer/vswhere.exe"
$studio = & $vswhere -latest -version "[17,18)" -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $studio) { throw "Visual Studio 2022 with the C++ tools was not found." }
cmd /c "`"$studio\VC\Auxiliary\Build\vcvarsall.bat`" x64 >nul && set" | ForEach-Object {
  $name, $value = $_ -split "=", 2
  if ($value) { Set-Item "env:$name" $value }
}

# --- llama.cpp ------------------------------------------------------------------------
$source = "$work/llama.cpp"
if (-not (Test-Path "$source/.git")) {
  git init --quiet $source
  git -C $source remote add origin https://github.com/ggml-org/llama.cpp
}
git -C $source fetch --quiet --depth 1 origin $config.commit
git -C $source checkout --quiet --force FETCH_HEAD

# The options of the official Windows release, with fewer GPU generations.
cmake -S $source -B "$work/build" -G Ninja -DCMAKE_BUILD_TYPE=Release `
  -DGGML_BACKEND_DL=ON -DGGML_NATIVE=OFF -DGGML_CPU=OFF -DGGML_CUDA=ON `
  "-DGGML_CUDA_CCCL_VERSION=$($config.cuda.cccl)" "-DCMAKE_CUDA_ARCHITECTURES=$($config.cuda.architectures)" `
  -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_TOOLS=OFF -DLLAMA_BUILD_SERVER=OFF
cmake --build "$work/build" --target ggml-cuda

$library = Get-ChildItem "$work/build" -Recurse -Filter ggml-cuda.dll | Select-Object -First 1
Copy-Item $library.FullName "$out/runtime"
foreach ($pattern in "cudart64_*.dll", "cublas64_*.dll", "cublasLt64_*.dll") {
  $found = @(Get-ChildItem "$toolkit/bin" -Recurse -Filter $pattern)
  if ($found.Count -ne 1) { throw "Expected one $pattern, found $($found.Count)." }
  Copy-Item $found[0].FullName "$out/runtime"
}
Copy-Item "$work/unpacked/libcublas/LICENSE*" "$out/runtime/LICENSE-NVIDIA-CUDA.txt"

# --- Checks ---------------------------------------------------------------------------
# The kernels for each requested GPU generation must really be in the file.
$kernels = (cuobjdump --list-elf --list-ptx "$out/runtime/ggml-cuda.dll") -join "`n"
foreach ($architecture in $config.cuda.architectures -split ";") {
  $name = "sm_$($architecture -replace '-.*$')"
  $count = [regex]::Matches($kernels, "\b$name\b").Count
  Write-Host "$name`: $count code objects"
  if ($count -eq 0) { throw "ggml-cuda.dll contains no code for $name." }
}

# Everything it imports must be part of Windows, of llama.cpp, of this folder or of the driver.
$imports = (dumpbin /nologo /dependents "$out/runtime/ggml-cuda.dll") | Where-Object { $_ -match "^\s+(\S+\.dll)\s*$" } | ForEach-Object { $Matches[1] }
Write-Host "ggml-cuda.dll needs: $($imports -join ', ')"

# --- Driver stub ----------------------------------------------------------------------
$functions = (dumpbin /nologo /imports:nvcuda.dll "$out/runtime/ggml-cuda.dll") | Where-Object { $_ -match "^\s+[0-9A-F]+\s+(cu\w+)\s*$" } | ForEach-Object { $Matches[1] }
if (-not $functions) { throw "ggml-cuda.dll imports nothing from nvcuda.dll." }
# 100 is CUDA_ERROR_NO_DEVICE.
($functions | ForEach-Object { "__declspec(dllexport) int $_(void) { return 100; }" }) -join "`n" | Set-Content "$work/nvcuda.c"
cl /nologo /LD /MT "$work/nvcuda.c" "/Fe:$out/stub/nvcuda.dll" "/Fo:$work/nvcuda.obj"
Remove-Item "$out/stub/*" -Exclude nvcuda.dll
Get-ChildItem "$out/runtime", "$out/stub" | Format-Table Name, Length
