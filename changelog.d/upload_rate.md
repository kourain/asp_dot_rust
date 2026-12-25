<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `HyperConfig.min_request_body_data_rate` ends uploads that are slower than a number of bytes per second. It works beside `request_body_read_timeout` or replaces it, and is off by default. [Upload timeouts](../docs/hyper_server.md#upload-timeouts)
