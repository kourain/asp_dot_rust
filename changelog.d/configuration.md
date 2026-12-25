<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- Environment variables such as `ASP_RS_MAIL__SMTP__PORT` and startup arguments such as `--mail.smtp.port` supply values for any bound configuration entry. The order is variables, TOML files, arguments, code, and the later source wins. [Configuration sources](../docs/appsettings.md#configuration-sources)
- `configure::<T>("mail.smtp")` binds a nested table.

## Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `configure::<T>("a.b")` bound the TOML key `"a.b"` | It binds the key `b` of the table `a` | Rename a key that contains a dot. |
