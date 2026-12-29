import pathlib
p = pathlib.Path('crates/orchestration/src/discovery_query_recovery.rs')
c = p.read_text()
lines = c.split('\n')
for i, line in enumerate(lines[1140:1160], start=1141):
    print(f'{i}: {line}')
