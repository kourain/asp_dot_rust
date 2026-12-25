<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `use_static_files()` sends `ETag` and `Last-Modified`, and answers 304 when the client has the current file. It also supports `If-Match`, `If-Unmodified-Since` and `If-Range`. [Static file caching](../docs/middleware.md#static-file-caching)

## Change

| Old | New | Note |
| --- | --- | --- |
| Browsers asked for a static file each time | They may use a cached file for some time, because it has `Last-Modified` | Set `Cache-Control: no-cache` to make them ask. [Static file caching](../docs/middleware.md#static-file-caching) |
| `use_compression()` removed a strong `ETag` | It becomes a weak one, such as `W/"1"` | Clients can reuse a compressed response after a 304. |
