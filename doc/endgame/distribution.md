# Distributing the Endgame Tables
Bart Massey and Claude, 2026-12-08

The endgame tables are too big for the Git repository: 2.3
GB for every table with up to 5 pieces, and about 135 GB
for 6 pieces. For now they are available on request, and
anyone can build them with `endgame` instead. This is the
plan for publishing them.

## Requirements

* Anyone can download the tables without an account.
* Nobody downloads them by accident: cloning the
  repository must stay small.
* A download can be checked against the code that uses
  it. Table files already name their format version and
  material in their header, but a solver fix could change
  values without changing the format.
* No bandwidth or storage quotas, since 6-piece and
  perhaps 7-piece tables are coming.
* Little to maintain.

GitHub LFS fails the last two: its free quota allows only
a few full downloads of the 5-piece tables a month, and the
6-piece tables would not fit at all. Portland State has
disk and bandwidth to spare, so the tables will live
there.

## Plan

1. **Static files at PSU.** Serve each build of the tables
   over HTTPS from a PSU web server, in a directory named
   for the build, such as
   `tablebases/v5-2026-12-08/KQk.tb`, with a `latest`
   link to the current build. Old builds stay, so old
   commits can still find their tables.

2. **A manifest in the repository.** Commit
   `tablebases/SHA256SUMS`, listing the build name and the
   SHA-256 hash of every table file. This ties each commit
   to the exact tables it was tested with, which is the
   main thing Git LFS would offer.

3. **A fetch command.** Add `endgame --fetch DIR`, or a
   small script, that downloads the tables named in the
   manifest into `DIR`, checks each hash, and skips files
   already present and correct. People who want only some
   tables can fetch those by name, or just download them
   by hand.

4. **Publishing.** After building new tables, regenerate
   the manifest, copy the build directory to PSU with
   `rsync`, move the `latest` link, and commit the
   manifest.

## Maybe Later

A Git LFS server at PSU, such as Forgejo or a standalone
LFS server, could serve the same tables as a working set
for people who prefer `git lfs pull`, with the static
files kept for everyone else. The pointer files would then
serve as the manifest. This is worth doing only if someone
asks for it: it adds a service to keep running, and
everyone fetching that way needs `git-lfs` installed.

## Where the Tables Are Now

The 5-piece tables are kept on Bart's machine, outside the
repository, in a directory that is not backed up: they can
always be rebuilt. Building and verifying them all with
`endgame --all 5 --verify` takes about 12 minutes on 24
CPUs.
