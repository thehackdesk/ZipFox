# Examples

```bash
# Pack a project with a hash manifest
zipfox create release.zip ./project --manifest

# Inspect before trusting
zipfox list release.zip
zipfox info release.zip
zipfox test release.zip

# Preview, then extract safely
zipfox extract release.zip --dry-run
zipfox extract release.zip --out ./restored

# Split a large file for transport, then rejoin it
zipfox split backup.tar.gz --size-mb 100
zipfox join backup.tar.gz.part001 --out backup.tar.gz
zipfox hash backup.tar.gz
```
