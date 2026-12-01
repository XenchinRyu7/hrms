# 1. Chef Base Stage
FROM lukemathwalker/cargo-chef:latest-rust-1-alpine AS chef
WORKDIR /app
RUN apk add --no-cache musl-dev

# 2. Planner Stage (Compute dependency recipe)
FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# 3. Builder Stage (Cache dependencies separately from app code)
FROM chef AS builder
ARG CARGO_BUILD_JOBS=2
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}

COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json

COPY . .
ARG SERVICE_NAME=auth-svc
RUN cargo build --release --bin ${SERVICE_NAME} && \
    cp /app/target/release/${SERVICE_NAME} /app/service-bin

# 4. Production Runtime Stage
FROM alpine:3.21
WORKDIR /app
RUN apk add --no-cache ca-certificates tzdata
COPY --from=builder /app/service-bin /app/server
CMD ["/app/server"]
