# Built from the root of the repository:
#   docker build -f backend/api/Dockerfile -t mm-api .
FROM rust:1.98.0-slim-trixie AS build
WORKDIR /src
# The image has the toolchain; rust-toolchain.toml would fetch mobile targets.
ENV RUSTUP_TOOLCHAIN=1.98.0
COPY . .
RUN cargo build --locked --release -p mm-api

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /src/target/release/mm-api /mm-api
ENV MM_API_ADDRESS=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["/mm-api"]
