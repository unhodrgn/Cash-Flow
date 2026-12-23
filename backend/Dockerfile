FROM rust:1-trixie AS build
WORKDIR /app
COPY . .
# No database here: the SQLx macros compile from .sqlx/.
ENV SQLX_OFFLINE=true
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/app/target \
    cargo build --release --locked --bin cashflow-api --bin create_invite \
    && mkdir /out && cp target/release/cashflow-api target/release/create_invite /out/

FROM debian:trixie-slim
COPY --from=build /out/ /usr/local/bin/
USER nobody
CMD ["cashflow-api"]
