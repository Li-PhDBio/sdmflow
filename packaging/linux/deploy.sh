#!/bin/sh
# Linux x86-64. The host only runs Docker commands; no compilers or package managers.
set -eu
cd "$(dirname "$0")"
port=8080
bind=127.0.0.1
name=sdmflow
data=
volume=
limit=2048
usage() {
    printf '%s\n' '用法: ./deploy.sh [--port 8080] [--data /绝对路径] [--bind 127.0.0.1] [--name sdmflow] [--volume 卷名] [--upload-mib 2048]'
}
die(){ printf '%s\n' "$*" >&2; exit 1; }
while [ "$#" -gt 0 ]; do
    case "$1" in -h|--help) usage; exit 0;; esac
    [ "$#" -ge 2 ] || die "缺少 $1 的值"
    case "$1" in
        --port) port=$2;;
        --bind) bind=$2;;
        --data) data=$2;;
        --name) name=$2;;
        --volume) volume=$2;;
        --upload-mib) limit=$2;;
        *) usage; die "未知选项 $1";;
    esac
    shift 2
done
case "$port" in ''|*[!0-9]*) die '端口必须为整数';; esac
[ "$port" -gt 0 ] && [ "$port" -lt 65536 ] || die '端口范围为 1 到 65535'
case "$limit" in ''|*[!0-9]*) die '上传上限必须为整数';; esac
[ "$limit" -gt 0 ] && [ "$limit" -lt 65537 ] || die '上传上限应在 1 到 65536 MiB 之间'
case "$bind" in ''|*[!0-9.]*) die '请设置服务器 IPv4 地址';; esac
case "$name" in ''|[!a-zA-Z0-9]*|*[!a-zA-Z0-9_.-]*) die '容器名格式无效';; esac
[ -n "$volume" ] || volume="${name}-workspace"
case "$volume" in ''|[!a-zA-Z0-9]*|*[!a-zA-Z0-9_.-]*) die '工作卷名格式无效';; esac
if [ -n "$data" ]; then
    case "$data" in /|*,*) die '请选择独立数据子目录，路径不能有逗号';; /*) :;; *) die '数据目录需要绝对路径';; esac
    [ -d "$data" ] || die '数据目录不存在'
    data=$(cd "$data" && pwd -P)
    case "$data" in /|/proc|/proc/*|/sys|/sys/*|/dev|/dev/*|/run|/run/*|/etc|/etc/*|/var/lib/docker|/var/lib/docker/*|*,*) die '请选择独立科研数据目录';; esac
fi
command -v docker >/dev/null || die '服务器需要可用的 Docker Engine'
platform=$(docker info --format '{{.OSType}}/{{.Architecture}}')
case "$platform" in linux/x86_64|linux/amd64) :;; *) die "当前镜像需要 Linux x86-64，检测到 $platform";; esac
if docker container inspect "$name" >/dev/null 2>&1; then
    die "已有容器 $name，未进行替换。请确认数据卷后再升级，或另设 --name。"
fi
[ -f image-id ] && [ -f image.tar.gz ] || die '请在完整的离线部署包中执行'
if command -v sha256sum >/dev/null; then sha256sum -c checksums.sha256; fi
local_image() {
    for expected in "$(cat image-id)" "$(cat config-id)"; do
        case "$expected" in sha256:*) :;; *) return 1;; esac
        local_id=$(docker image inspect --format '{{.Id}}' "$expected" 2>/dev/null) || continue
        if [ "$local_id" = "$expected" ]; then echo "$expected"; return 0; fi
    done
    return 1
}
if ! image=$(local_image); then
    docker load --input image.tar.gz
    image=$(local_image) || die '载入后镜像标识不匹配'
fi
if docker volume inspect "$volume" >/dev/null 2>&1; then
    owner=$(docker volume inspect --format '{{ index .Labels "org.sdmflow.role" }}' "$volume")
    [ "$owner" = workspace ] || die "卷 $volume 不是本安装器创建的工作卷，未写入。请更换 --volume。"
    busy=$(docker ps --filter "volume=$volume" --format '{{.Names}}')
    [ -z "$busy" ] || die "卷 $volume 正被 $busy 使用，本次未启动。"
else
    docker volume create --label org.sdmflow.role=workspace "$volume" >/dev/null
fi
uid=$(id -u); gid=$(id -g)
if [ "$uid" = 0 ]; then uid=65532; gid=65532; fi
set -- --name "$name" --init --restart unless-stopped \
    --user "$uid:$gid" --security-opt=no-new-privileges --cap-drop ALL --read-only \
    --memory 6g --memory-swap 6g --cpus 4 --pids-limit 384 \
    --tmpfs /tmp:rw,noexec,nosuid,nodev,size=256m \
    --mount "type=volume,source=$volume,target=/storage" \
    --publish "$bind:$port:8080" --env "SDMFLOW_UPLOAD_MIB=$limit" \
    --log-opt max-size=8m --log-opt max-file=3
if [ -n "$data" ]; then
    set -- "$@" --mount "type=bind,source=$data,target=/data,readonly" --env SDMFLOW_DATA=/data
fi
if [ "$bind" != 127.0.0.1 ]; then
    echo "已选择网络监听。请仅在受信网络中使用，跨网使用需配置 HTTPS。"
fi
docker run --pull=never -d "$@" "$image"
count=0
until docker exec "$name" /opt/sdmflow/sdmflow-server health >/dev/null 2>&1; do
    count=$((count+1))
    [ "$count" -lt 22 ] || die "服务尚未就绪。请查看 docker logs $name，保留数据卷 $volume。"
    sleep 1
done
printf '已启动 %s   http://%s:%s/   工作卷 %s\n' "$name" "$bind" "$port" "$volume"
printf '仅在自己的安全终端读取令牌： docker exec %s /opt/sdmflow/sdmflow-server token\n' "$name"
