# Drive-redirection patch (ironrdp-rdpdr-native 0.9.1)

`vendor/ironrdp-rdpdr-native` is the published 0.9.1 crate, license files
retained, selected by a `path` dependency in `Cargo.toml`. It must be bumped
together with `ironrdp-rdpdr` / `ironrdp-svc` (same 0.9/0.10 line).

## Changes from upstream

`src/nix/backend.rs`, `make_query_dir_resp`: the unix backend answered only
`FILE_BOTH_DIRECTORY_INFORMATION` and returned `STATUS_NOT_SUPPORTED` for every
other directory layout. Windows Explorer does not list a folder with `both`
alone — while copying files onto the redirected drive it re-reads the
destination folder with `FILE_FULL_DIRECTORY_INFORMATION` (and `FILE_DIRECTORY_INFORMATION`
on some builds). That single refusal made Explorer abandon the copy: the
destination folder was created and rolled back, no write reached the client.

The patched function builds `FileBothDirectoryInformation`, `FileFullDirectoryInformation`
or `FileDirectoryInformation` as asked; unknown classes still return
`STATUS_NOT_SUPPORTED`, but now log the class.

Upstream 0.9.1 is the newest release of the crate, so there is no version to
move to; drop this copy once upstream handles more than `both`.
