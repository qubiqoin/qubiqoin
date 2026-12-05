# Host side of the fuzzing container. Run from the repository root.
#
#   powershell -File fuzz\docker\run.ps1 image          build the image qbq-fuzz:1
#   powershell -File fuzz\docker\run.ps1 up             start the container qbq-fuzz-run (8 CPUs, 12 GB)
#   powershell -File fuzz\docker\run.ps1 sh <args..>    fuzz.sh <args..> inside it (sync, build, run, all, ...)
#   powershell -File fuzz\docker\run.ps1 down           stop and remove the container
#
# What is mounted:
#   .local\fuzz\src  -> /src-ro  read-only: `git archive HEAD` plus a mirror of fuzz\
#                                (made by fuzz\scripts\sync.ps1; never the live working tree)
#   .local\fuzz\out  -> /out     corpus, artifacts, logs, statistics
#   volume qbq-fuzz-target -> /target   the cargo target directory
# Only objects whose names start with qbq-fuzz are created or touched.
param(
    [Parameter(Mandatory = $true, Position = 0)][string]$Command,
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Rest
)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$work = Join-Path $root '.local\fuzz'
$image = 'qbq-fuzz:1'
$name = 'qbq-fuzz-run'

switch ($Command) {
    'image' {
        & docker build -t $image -f (Join-Path $root 'fuzz\docker\Dockerfile') (Join-Path $root 'fuzz\docker')
    }
    'up' {
        New-Item -ItemType Directory -Force (Join-Path $work 'out') | Out-Null
        & docker run -d --name $name --cpus 8 --memory 12g --memory-swap 12g --shm-size 2g `
            -v "$(Join-Path $work 'src'):/src-ro:ro" `
            -v "$(Join-Path $work 'out'):/out" `
            -v 'qbq-fuzz-target:/target' `
            $image sleep infinity
    }
    'sh' {
        & docker exec $name bash /src-ro/fuzz/docker/fuzz.sh @Rest
    }
    'down' {
        & docker rm -f $name
    }
    default { throw "unknown command $Command" }
}
exit $LASTEXITCODE
