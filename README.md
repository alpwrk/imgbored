# imgbored

A text-free imageboard: public gallery on `/`, upload and delete on
`/admindash`. Rust + axum, SQLite, server-side JPEG derivatives.

The public page is nothing but images on black. The admin page shows the exact
same gallery, but clicking an image opens it with a delete action.

## Run

```sh
cargo run
```

First start:

- creates `data/` with the SQLite database and image folders
- generates 100 abstract demo images (varied resolutions and aspect ratios)
- creates a random admin password in `data/admin_password` and prints it

Open http://127.0.0.1:3000/ and http://127.0.0.1:3000/admindash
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

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `BIND_ADDR` | `127.0.0.1:3000` | Listen address |
| `DATA_DIR` | `data` | Database and image storage |
| `ADMIN_USER` | `admin` | Basic auth user |
| `ADMIN_PASSWORD` | generated | Basic auth password; if unset, a random one is stored in `$DATA_DIR/admin_password` |
| `MAX_UPLOAD_MB` | `50` | Per-file upload limit |
| `SEED_DEMO` | `1` | Generate demo images on first start (`0` disables) |
| `SEED_COUNT` | `100` | Number of demo images |

`.env` is loaded on start if present; see `.env.example`.

## How it works

- Uploads are validated by magic bytes (JPEG/PNG/WebP), orientation-corrected,
  and re-encoded to two JPEG derivatives: full view (max 2000px) and grid thumb
  (max 800px). Originals are discarded, so EXIF stays out of the public files.
- The gallery is packed into justified rows on the client: every row fills the
  1600px content column exactly with zero gaps, rows vary in height and images
  in width. The final partial row is centered; leftover space is black.
- Deleting removes the database row and both files.
- Basic auth is applied to `/admindash` and `/api/admin/*`. Mutating requests
  also need the `X-Requested-With: imgbored` header, which cross-origin forms
  cannot send.

## Security note

HTTP Basic auth sends credentials with every request. Keep the default bind on
`127.0.0.1` or put the service behind a TLS reverse proxy if it is reachable
from a network. There is no logout that reliably clears browser credentials;
closing the browser does.
