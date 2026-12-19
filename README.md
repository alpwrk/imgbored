# imgbored

A text-free imageboard: public gallery on `/`, upload and delete on
`/admin`. Rust + axum, SQLite, server-side JPEG derivatives.

The public page is nothing but images on black. The admin page shows the exact
same gallery, but clicking an image opens it with a delete action and a footer
text editor.

## Run

```sh
cargo run
```

First start:

- creates `data/` with the SQLite database and image folders
- generates 100 abstract demo images (varied resolutions and aspect ratios)
- creates a random admin password in `data/admin_password` and prints it

Open http://127.0.0.1:3000/ and http://127.0.0.1:3000/admin
(username `admin`).

You can also run fully with environment variables:

```sh
ADMIN_PASSWORD=secret BIND_ADDR=0.0.0.0:3000 cargo run
```

## Commands

```sh
cargo run                  # serve
cargo run -- seed          # add 100 more demo images
cargo run -- seed --count 25
cargo test
cargo clippy -- -D warnings
```

## Docker

A multi-stage Alpine image is included. Static assets are embedded in the
binary; only `/data` (SQLite database and images) needs to persist.

Quick start:

```sh
cp .env.example .env
# edit .env and set ADMIN_PASSWORD
docker compose up -d --build
```

Open http://127.0.0.1:3000/ and http://127.0.0.1:3000/admin.

- Compose publishes the port on `127.0.0.1` only. Change
  `"127.0.0.1:3000:3000"` to `"3000:3000"` if it must be reachable from other
  machines, and put a TLS reverse proxy in front.
- Data lives in the `imgbored-data` volume. `docker compose down` keeps it;
  `docker compose down -v` deletes it.
- `SEED_DEMO` is passed through from `.env`. Set it to `0` for an empty board
  (the compose fallback is `0` when the variable is not set at all).
- `ADMIN_PASSWORD` is required by compose and read from `.env`.

Common commands:

```sh
docker compose logs -f          # follow logs
docker compose ps               # status and health
docker compose up -d --build    # rebuild after changes
docker compose down             # stop, keep the volume
```

### Published image

The GitHub Actions workflow (`.github/workflows/docker.yml`) builds and pushes
the image to GitHub Packages on every push to `main` and for `v*` tags. The
package is private.

```sh
docker login ghcr.io -u alpwrk          # PAT with read:packages
docker pull ghcr.io/alpwrk/imgbored:latest
```

Tags are `latest` (default branch), `sha-<short>`, and the git tag for `v*`
releases. `compose.yaml` already uses that image name, so local builds are
tagged for GHCR as well. To run the published image without building, remove
the `build:` block from the service.

### Example compose.yaml

The image is private, so log in first:

```sh
docker login ghcr.io -u alpwrk          # PAT with read:packages
```

```yaml
name: imgbored

services:
  imgbored:
    # Published image. Replace with `build: .` for a local build.
    image: ghcr.io/alpwrk/imgbored:latest
    restart: unless-stopped
    ports:
      # Localhost only. Use "3000:3000" plus a TLS reverse proxy to expose it.
      - "127.0.0.1:3000:3000"
    environment:
      BIND_ADDR: 0.0.0.0:3000
      DATA_DIR: /data
      ADMIN_USER: ${ADMIN_USER:-admin}
      ADMIN_PASSWORD: ${ADMIN_PASSWORD:?set ADMIN_PASSWORD in .env}
      MAX_UPLOAD_MB: ${MAX_UPLOAD_MB:-50}
      SEED_DEMO: ${SEED_DEMO:-0}
      RUST_LOG: ${RUST_LOG:-info}
      SITE_TITLE: ${SITE_TITLE:-imgbored}
      SITE_ICON_PATH: ${SITE_ICON_PATH:-}
    volumes:
      - imgbored-data:/data
      # Optional custom favicon; also set SITE_ICON_PATH=/data/icon.png
      # - ./icon.png:/data/icon.png:ro

volumes:
  imgbored-data:
    name: imgbored-data
```

Create a `.env` next to the compose file:

```sh
ADMIN_PASSWORD=change-me
SITE_TITLE=imgbored
# SITE_ICON_PATH=/data/icon.png
```

Start it with `docker compose up -d`. The database and images live in the
`imgbored-data` volume; `docker compose down -v` deletes them.

`SITE_ICON_PATH` only changes the browser tab. `SITE_ICON_PATH` points to a file
inside the container (PNG, SVG, ICO or WebP); the app serves it at `/favicon`.
Mount your icon read-only and point the variable at it, as shown above.

The footer text is edited from the admin dashboard (`/admin`). Click **Footer**
in the bottom bar, type the text, and hit **Save**. The text appears centered
below the gallery on the public page with line breaks preserved. Clear the
field and save to remove it.

The compose build uses `network: host` for `RUN` steps. This is needed on
hosts where containers cannot reach the host resolver (`127.0.0.53` from
systemd-resolved), which otherwise makes `apk` fail with DNS errors. If you
prefer a global fix, configure DNS in `/etc/docker/daemon.json` and remove that
option.

If `docker compose` fails with `permission denied` on the socket, either keep
using `sudo` or add yourself to the docker group once:

```sh
sudo usermod -aG docker "$USER"   # then log out and back in
```

The container starts as root only to take ownership of `/data`, then drops to
UID/GID `10001` (`imgbored`).

Backup and restore:

```sh
docker run --rm -v imgbored-data:/data -v "$PWD":/backup alpine \
  tar czf /backup/imgbored-data.tar.gz -C /data .

docker run --rm -v imgbored-data:/data -v "$PWD":/backup alpine \
  sh -c 'cd /data && tar xzf /backup/imgbored-data.tar.gz'
```

To use a host directory instead of the named volume, replace the volume entry
in `compose.yaml`:

```yaml
    volumes:
      - ./data:/data
```

Multi-arch build:

```sh
docker buildx build --platform linux/amd64,linux/arm64 \
  -t yourname/imgbored:latest --push .
```

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `BIND_ADDR` | `127.0.0.1:3000` | Listen address |
| `DATA_DIR` | `data` | Database and image storage |
| `ADMIN_USER` | `admin` | Basic auth user |
| `ADMIN_PASSWORD` | generated | Basic auth password; if unset, a random one is stored in `$DATA_DIR/admin_password` |
| `SITE_TITLE` | `imgbored` | Browser tab title |
| `SITE_ICON_PATH` | embedded SVG | Path to a custom favicon inside the container (PNG/SVG/ICO/WebP) |
| `MAX_UPLOAD_MB` | `50` | Per-file upload limit |
| `SEED_DEMO` | `1` | Generate demo images on first start (`0` disables) |
| `SEED_COUNT` | `100` | Number of demo images |

`.env` is loaded on start if present; see `.env.example`.

## How it works

- Uploads are validated by magic bytes (JPEG/PNG/WebP), orientation-corrected,
  and re-encoded to two JPEG derivatives: full view (max 2000px) and grid thumb
  (max 800px). Originals are discarded, so EXIF stays out of the public files.
- The gallery is packed into variable-width masonry columns on the client:
  columns touch with zero gaps, every image keeps its aspect ratio, and each
  image is placed in the shortest column. The column count and widths follow
  the viewport (4/3/2/1 columns).
- Deleting removes the database row and both files.
- Basic auth is applied to `/admin` and `/api/admin/*`. Mutating requests
  also need the `X-Requested-With: imgbored` header, which cross-origin forms
  cannot send.

## Security note

HTTP Basic auth sends credentials with every request. Keep the default bind on
`127.0.0.1` or put the service behind a TLS reverse proxy if it is reachable
from a network. There is no logout that reliably clears browser credentials;
closing the browser does.
