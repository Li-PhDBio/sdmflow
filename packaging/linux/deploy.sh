#!/bin/sh
# Run from the offline kit. Only the operator can change a Docker mapping.
set -eu
cd "$(dirname "$0")"
port=${SDMFLOW_PORT-8080}
bind=127.0.0.1
name=sdmflow
data=
volume=
limit=2048
listen=
configure=0
change=0
install_args=0
seen=' '
server=/opt/sdmflow/sdmflow-server
usage() {
    printf '%s\n' \
        '新建  ./deploy.sh [--configure] [--port 8080] [--listen-port 8080] [--name sdmflow]' \
        '      [--data /绝对路径] [--bind 127.0.0.1] [--volume 卷名] [--upload-mib 2048]' \
        '改端口  ./deploy.sh --name sdmflow --change-port 19090 [--listen-port 8123]' \
        '默认只发布到本机回环地址。未指定 --listen-port 时内部端口随外部端口调整。'
}
die(){ printf '%s\n' "$*" >&2; exit 1; }
valid_number() {
    case "$1" in ''|0*|*[!0-9]*|??????*) die "$3 必须为 1 到 $2 的十进制整数，不加前导零";; esac
    [ "$1" -le "$2" ] || die "$3 范围为 1 到 $2"
}
identifier() {
    case "$1" in ''|[!a-zA-Z0-9]*|*[!a-zA-Z0-9_.-]*) die "$2 格式无效";; esac
    [ "${#1}" -le 128 ] || die "$2 过长"
}
ipv4() {
    case "$1" in ''|*[!0-9.]*|.*|*.|*..*) die '请设置合法的服务器 IPv4 地址';; esac
    saved_ifs=$IFS; IFS=.
    set -- $1
    IFS=$saved_ifs
    [ "$#" -eq 4 ] || die '服务器 IPv4 地址须有四段'
    for octet do
        case "$octet" in ????*|0?*) die 'IPv4 地址格式无效';; esac
        [ "$octet" -le 255 ] || die 'IPv4 地址超出范围'
    done
}
while [ "$#" -gt 0 ]; do
    case "$1" in -h|--help) usage; exit 0;; esac
    case "$seen" in *" $1 "*) die "选项重复 $1";; esac
    seen="$seen$1 "
    case "$1" in --configure) configure=1; install_args=1; shift; continue;; esac
    [ "$#" -ge 2 ] && [ -n "$2" ] || die "缺少 $1 的值"
    case "$1" in
        --port) port=$2; install_args=1;;
        --change-port) port=$2; change=1;;
        --listen-port) listen=$2;;
        --name) name=$2;;
        --bind) bind=$2; install_args=1;;
        --data) data=$2; install_args=1;;
        --volume) volume=$2; install_args=1;;
        --upload-mib) limit=$2; install_args=1;;
        *) usage; die "未知选项 $1";;
    esac
    shift 2
done
[ "$change" -eq 0 ] || [ "$install_args" -eq 0 ] || die '调整端口时仅可指定 --name 与 --listen-port'
if [ "$configure" = 1 ]; then
    printf '服务器端口 [%s] ' "$port"; IFS= read -r answer || die '未收到端口'
    port=${answer:-$port}
    printf '容器内监听端口 [%s] ' "${listen:-$port}"; IFS= read -r answer || die '未收到端口'
    listen=${answer:-$listen}
fi
listen=${listen:-$port}
valid_number "$port" 65535 '服务器端口'
valid_number "$listen" 65535 '容器内端口'
identifier "$name" '容器名'
valid_number "$limit" 65536 '上传上限 MiB'
ipv4 "$bind"
command -v docker >/dev/null || die '服务器需要可用的 Docker Engine'
platform=$(docker info --format '{{.OSType}}/{{.Architecture}}')
case "$platform" in linux/x86_64|linux/amd64) :;; *) die "当前镜像需要 Linux x86-64，检测到 $platform";; esac

inspect(){ docker container inspect --format "$1" "$old"; }
read_existing() {
    old=$(docker container inspect --format '{{.Id}}' "$name") || die "找不到容器 $name"
    [ "$(inspect '{{.Name}}')" = "/$name" ] || die '需要完整的容器名称'
    [ "$(inspect '{{index .Config.Labels "org.sdmflow.managed"}}')" = '1' ] || die '仅支持本版安装器管理的实例，原容器未改变'
    [ "$(inspect '{{.State.Running}}')" = true ] || die '原实例未运行'
    image=$(inspect '{{.Image}}')
    user=$(inspect '{{.Config.User}}')
    volume=$(inspect '{{range .Mounts}}{{if and (eq .Destination "/storage") (eq .Type "volume") .RW}}{{.Name}}{{end}}{{end}}')
    data=$(inspect '{{range .Mounts}}{{if and (eq .Destination "/data") (eq .Type "bind") (not .RW)}}{{.Source}}{{end}}{{end}}')
    limit=$(inspect '{{index .Config.Labels "org.sdmflow.upload-mib"}}')
    valid_number "$limit" 65536 '上传上限 MiB'
    bind=$(inspect '{{index .Config.Labels "org.sdmflow.bind"}}')
    ipv4 "$bind"
    count=$(inspect '{{range $key,$items := .HostConfig.PortBindings}}{{len $items}}{{end}}')
    [ "$count" = 1 ] && [ "$(inspect '{{len .HostConfig.PortBindings}}')" = 1 ] || die '非单一端口映射，未更改'
    current=$(inspect '{{range $internal,$items := .HostConfig.PortBindings}}{{range $items}}{{.HostIp}}:{{.HostPort}}:{{$internal}}{{end}}{{end}}')
    case "$current" in "$bind:"*"/tcp") :;; *) die '端口映射与部署信息不一致';; esac
    endpoints=${current#*:}
    public=${endpoints%%:*}
    internal=${endpoints#*:}
    internal=${internal%/tcp}
    valid_number "$public" 65535 '原服务器端口'
    valid_number "$internal" 65535 '原容器内端口'
    expected=$(printf '%s\n' "SDMFLOW_UPLOAD_MIB=$limit" "SDMFLOW_HOST_PORT=$public" "SDMFLOW_HOST_BIND=$bind" "SDMFLOW_INSTANCE=$name" "SDMFLOW_PORT=$internal" | LC_ALL=C sort)
    metadata=$(inspect '{{range .Config.Env}}{{$k := index (split . "=") 0}}{{if or (eq $k "SDMFLOW_UPLOAD_MIB") (eq $k "SDMFLOW_HOST_PORT") (eq $k "SDMFLOW_HOST_BIND") (eq $k "SDMFLOW_INSTANCE") (eq $k "SDMFLOW_PORT")}}{{println .}}{{end}}{{end}}')
    actual=$(printf '%s\n' "$metadata" | LC_ALL=C sort)
    [ "$expected" = "$actual" ] || die '端口或实例元数据已变化，原容器未更改'
    [ "$current" != "$bind:$port:$listen/tcp" ] || die '端口没有变化'
    [ -n "$volume" ] && [ -n "$user" ] || die '工作卷或用户信息不完整'
    expected=1; [ -z "$data" ] || expected=2
    [ "$(inspect '{{len .Mounts}}')" = "$expected" ] || die '原实例挂载方式已变化，请手动检查'
    [ "$(docker ps --no-trunc --filter "volume=$volume" --format '{{.ID}}')" = "$old" ] || die '工作卷状态异常，请检查其他实例'
}
old=
if [ "$change" = 1 ]; then
    read_existing
else
    if docker container inspect "$name" >/dev/null 2>&1; then
        die "已有容器 $name。请另设 --name 或使用 --change-port 调整原服务。"
    fi
    uid=$(id -u); gid=$(id -g)
    if [ "$uid" = 0 ]; then uid=65532; gid=65532; fi
    user="$uid:$gid"
    [ -n "$volume" ] || volume="${name}-workspace"
fi
identifier "$volume" '工作卷名'
if [ -n "$data" ]; then
    case "$data" in /|*,*) die '请选择独立数据子目录，路径不能有逗号';; /*) :;; *) die '数据目录需要绝对路径';; esac
    [ -d "$data" ] || die '数据目录不存在'
    case "$data" in *'
'*) die '数据路径不可含换行';; esac
    data=$(CDPATH= cd "$data" && pwd -P)
    case "$data" in /|/proc|/proc/*|/sys|/sys/*|/dev|/dev/*|/run|/run/*|/etc|/etc/*|/var/lib/docker|/var/lib/docker/*|*,*) die '请选择独立科研数据目录';; esac
fi
local_image() {
    for expected in "$(cat image-id)" "$(cat config-id)"; do
        case "$expected" in sha256:*) :;; *) return 1;; esac
        local_id=$(docker image inspect --format '{{.Id}}' "$expected" 2>/dev/null) || continue
        if [ "$local_id" = "$expected" ]; then echo "$expected"; return 0; fi
    done
    return 1
}
if [ "$change" = 0 ]; then
    [ -f image-id ] && [ -f image.tar.gz ] || die '请在完整的离线部署包中执行'
    command -v sha256sum >/dev/null || die '部署包须用 sha256sum 核验'
    sha256sum -c checksums.sha256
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
fi

# Stage without running a second server on the workspace. All cleanup uses immutable
# container IDs returned by Docker, never a name which could have changed owners.
target=$name
backup="$name-previous-$$"
if [ "$change" = 1 ]; then target="$name-pending-$$"; fi
set -- --name "$target" --init --restart unless-stopped \
    --label org.sdmflow.managed=1 --label "org.sdmflow.bind=$bind" \
    --label "org.sdmflow.upload-mib=$limit" \
    --user "$user" --security-opt=no-new-privileges --cap-drop ALL --read-only \
    --memory 6g --memory-swap 6g --cpus 4 --pids-limit 384 \
    --tmpfs /tmp:rw,noexec,nosuid,nodev,size=256m \
    --mount "type=volume,source=$volume,target=/storage" \
    --publish "$bind:$port:$listen" --env "SDMFLOW_UPLOAD_MIB=$limit" \
    --env "SDMFLOW_HOST_PORT=$port" --env "SDMFLOW_HOST_BIND=$bind" \
    --env "SDMFLOW_INSTANCE=$name" --env "SDMFLOW_PORT=$listen" \
    --log-opt max-size=8m --log-opt max-file=3
if [ -n "$data" ]; then
    set -- "$@" --mount "type=bind,source=$data,target=/data,readonly" --env SDMFLOW_DATA=/data
fi
case "$bind" in 127.*) :;; *) echo '请仅在受信网络中监听，跨网使用需配置 HTTPS。';; esac
ready() {
    count=0
    until docker exec "$1" "$server" health >/dev/null 2>&1; do
        count=$((count+1))
        [ "$count" -lt 22 ] || return 1
        sleep 1
    done
}
new=
paused=0
rollback() {
    rc=$?
    trap - EXIT HUP INT TERM
    set +e
    if [ -n "$new" ]; then
        docker rm -f "$new" >/dev/null || {
            printf '候选容器无法移除，请核查 %s，未同时运行旧实例。\n' "$new" >&2
            exit 1
        }
    fi
    if [ "$paused" = 1 ]; then
        if [ "$(inspect '{{.Name}}')" = "/$backup" ]; then docker rename "$old" "$name"; fi
        if [ "$(inspect '{{.State.Running}}')" != true ]; then docker start "$old" >/dev/null; fi
        if ready "$old" && docker exec "$old" "$server" port-resume && [ "$(inspect '{{.Name}}')" = "/$name" ]; then
            printf '已恢复原容器和端口。工作卷 %s 保留。\n' "$volume" >&2
        else
            printf '恢复未通过健康检查，请检查容器 %s 和工作卷 %s。\n' "$old" "$volume" >&2
        fi
    fi
    exit "$rc"
}
trap rollback EXIT
trap 'exit 1' HUP INT TERM
created=$(docker create --pull=never "$@" "$image") || die '未创建新容器，原服务未更改'
case "$created" in ''|*[!0-9a-f]*) die '未收到有效容器标识';; esac
[ "${#created}" = 64 ] || die '未收到完整容器标识'
new=$created
if [ "$change" = 1 ]; then
    interrupted=0
    trap 'interrupted=1' HUP INT TERM
    docker exec "$old" "$server" port-pause
    paused=1
    trap 'exit 1' HUP INT TERM
    [ "$interrupted" = 0 ] || die '端口变更中断'
    docker stop -t 15 "$old" >/dev/null
    docker rename "$old" "$backup"
    docker rename "$new" "$name"
fi
docker start "$new" >/dev/null
ready "$new" || die '新监听未通过健康检查'
# Commit before admitting writes. A signal received after this point must not
# delete a healthy instance which may already be accepting new submissions.
trap - EXIT
trap '' HUP INT TERM
if [ -n "$old" ]; then
    docker exec "$new" "$server" port-resume || die "健康检查通过，但写入仍暂停。请运行 docker exec $name $server port-resume"
    docker rm "$old" >/dev/null || printf '旧容器 %s 已停用，尚未移除。\n' "$backup" >&2
fi
printf '已启动 %s   http://%s:%s/   容器内端口 %s   工作卷 %s\n' "$name" "$bind" "$port" "$listen" "$volume"
printf '仅在自己的安全终端读取令牌  docker exec %s /opt/sdmflow/sdmflow-server token\n' "$name"
