ARG BASE=scratch
FROM $BASE
COPY rootfs/ /
USER 65532:65532
WORKDIR /opt/sdmflow
ENV SDMFLOW_WORK=/storage/workspace HOME=/tmp
EXPOSE 8080
ENTRYPOINT ["/opt/sdmflow/sdmflow-server"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=4s --retries=3 CMD ["/opt/sdmflow/sdmflow-server","health"]
LABEL org.opencontainers.image.title="Sdmflow" org.opencontainers.image.version="0.29.0" org.opencontainers.image.description="Local-first Linux species distribution workbench"
