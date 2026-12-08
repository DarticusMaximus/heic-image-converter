ARG BASE_IMAGE=ubuntu@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
FROM ${BASE_IMAGE}

SHELL ["/bin/bash", "-o", "pipefail", "-c"]

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ubuntu-desktop-minimal \
        fuse3 \
        xvfb \
        xdotool \
        fonts-dejavu-core \
        strace \
        gcc \
        libc6-dev \
    && rm -rf /var/lib/apt/lists/*

COPY tests/inject-connect.c /tmp/inject-connect.c
RUN set -e; \
    gcc -shared -fPIC -O2 -o /usr/local/lib/hic-inject-connect.so /tmp/inject-connect.c -lc; \
    rm -f /tmp/inject-connect.c; \
    test -s /usr/local/lib/hic-inject-connect.so

RUN set -e; \
    userdel --remove ubuntu 2>/dev/null || true; \
    groupdel ubuntu 2>/dev/null || true; \
    useradd --uid 1000 --user-group --create-home \
        --home-dir /home/tester --shell /bin/bash tester; \
    install -d -m 700 -o tester -g tester /run/user/1000
