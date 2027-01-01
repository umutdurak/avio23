# Vendored `a653rs-linux`

This directory is a copy of the DLR ARINC 653 partition/hypervisor for Linux,
not a git submodule. It sits inside the repository so that `docker compose
build` works from a single checkout, and so that the one local change below
survives.

| | |
|---|---|
| Upstream | <https://github.com/DLR-FT/a653rs-linux> |
| Commit | `7185024009d3db313f4978c46f7260f54dd90d5f` |
| Version | `0.2.2` (`hypervisor/Cargo.toml`, `partition/Cargo.toml`, `core/Cargo.toml`) |
| Upstream date | 2024-11-06 |
| Verified | 2027-01-01, by extracting `codeload.github.com/DLR-FT/a653rs-linux/tar.gz/7185024…` and diffing the trees |

The tree matches that commit file for file, including `Cargo.lock`, with one
deliberate exception:

```diff
--- hypervisor/src/hypervisor/partition.rs
+++ hypervisor/src/hypervisor/partition.rs
             let mut command = Command::new("/bin");
             let mut command = command
-                .stdout(Stdio::null())
+                .stdout(Stdio::inherit())
                 .stdin(Stdio::null())
-                .stderr(Stdio::null())
+                .stderr(Stdio::inherit())
```

Upstream discards a partition's stdout and stderr. Avio23 is a teaching
platform: `docker compose logs` is how a student sees their partition, so the
partition process keeps the container's stdout/stderr. Revert this and the
whole demo goes silent.

## Re-syncing with upstream

```bash
cd /tmp && rm -rf a653rs-check && mkdir a653rs-check && cd a653rs-check
curl -sSL https://codeload.github.com/DLR-FT/a653rs-linux/tar.gz/<commit> -o up.tgz
tar xzf up.tgz
diff -ru a653rs-linux-<commit> ~/Code/avio23/Avio23/platform/a653rs-linux
```

Apply the hunk above to the new tree, update the table, rebuild the image, and
run `tools/up.sh` to confirm all partitions still report in.

## Licence

MIT / Apache-2.0, as upstream: `LICENSE-MIT` and `LICENSE-APACHE` in this
directory. The Avio23 wrapper and the course material are MIT.
