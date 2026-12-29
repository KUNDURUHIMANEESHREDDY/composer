import pathlib
p = pathlib.Path('crates/orchestration/src/discovery_query_recovery.rs')
c = p.read_text()
lines = c.split('\n')
# Show lines around the query generation
for i, line in enumerate(lines[653:682], start=654):
    print(f'{i}: {line}')
