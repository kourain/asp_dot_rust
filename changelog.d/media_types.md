<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## Fix

- `Body` and `FromBody` read `application/*+json` and `application/*+xml` bodies, such as `application/cloudevents+json`. They used to answer 422.
