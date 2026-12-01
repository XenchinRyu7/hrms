# 1. Workspace Build Stage
FROM rust:alpine AS builder

WORKDIR /app

RUN apk add --no-cache musl-dev

COPY Cargo.toml Cargo.lock* ./
COPY shared-kernel ./shared-kernel
COPY auth-svc ./auth-svc
COPY core-hr-svc ./core-hr-svc
COPY workforce-svc ./workforce-svc
COPY payroll-svc ./payroll-svc
COPY audit-svc ./audit-svc

ARG SERVICE_NAME=auth-svc
RUN cargo build --release --bin ${SERVICE_NAME} && \
    cp /app/target/release/${SERVICE_NAME} /app/service-bin

# 2. Production Runtime Stage
FROM alpine:3.21

WORKDIR /app

RUN apk add --no-cache ca-certificates tzdata

COPY --from=builder /app/service-bin /app/server

CMD ["/app/server"]
