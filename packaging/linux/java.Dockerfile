FROM docker.m.daocloud.io/library/ubuntu:22.04
ARG APT_MIRROR=http://mirrors.tuna.tsinghua.edu.cn/ubuntu
RUN sed -i -e "s|http://archive.ubuntu.com/ubuntu|$APT_MIRROR|g" -e "s|http://security.ubuntu.com/ubuntu|$APT_MIRROR|g" /etc/apt/sources.list \
 && apt-get -o Acquire::Retries=3 update \
 && DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y --no-install-recommends openjdk-17-jre-headless \
 && apt-get clean && rm -rf /var/lib/apt/lists/*
COPY Maxent/ /opt/sdmflow/Maxent/
ENV HOME=/tmp
