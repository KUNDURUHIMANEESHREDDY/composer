import pathlib
p = pathlib.Path('crates/orchestration/src/discovery_query_recovery.rs')
c = p.read_text()
c = c.replace('    # Collect meaningful terms from between the operation verb and "to"/"into".', '    // Collect meaningful terms from between the operation verb and "to"/"into".')
c = c.replace('    # These are usually more specific than the singular input field name alone.', '    // These are usually more specific than the singular input field name alone.')
p.write_text(c)
print('FIXED')
