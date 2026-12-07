use super::*;

fn sample(pid: u32, user: &str, command: &str, ports: &[u16]) -> ProcInfo {
    ProcInfo {
        pid,
        user: user.into(),
        cpu: 1.0,
        mem: 2.0,
        mem_mb: 128.5,
        command: command.into(),
        ports: ports.to_vec(),
    }
}

#[test]
fn marks_owner_and_preserves_source_tab() {
    let input = vec![sample(10, "alice", "own", &[]), sample(11, "root", "other", &[])];
    let rows = proc_rows(&input, "alice", "term-a", "");
    assert!(rows[0].own_process);
    assert!(!rows[1].own_process);
    assert!(rows.iter().all(|row| row.tab_id.as_str() == "term-a"));
    assert_eq!(rows[0].mem_mb.as_str(), "128.5");
}

#[test]
fn privilege_rules_match_effective_login_user() {
    assert!(!process_needs_root("alice", "alice"));
    assert!(process_needs_root("alice", "root"));
    assert!(process_needs_root("alice", "bob"));
    assert!(!process_needs_root("root", "root"));
    assert!(!process_needs_root("root", "alice"));
}

#[test]
fn search_matches_command_name_pid_and_port() {
    let input = vec![
        sample(4242, "mysql", "/usr/sbin/mysqld --defaults-file=/etc/my.cnf", &[3306]),
        sample(900, "root", "nginx: worker process", &[80, 443]),
        sample(71, "root", "/usr/bin/python3 app.py", &[]),
    ];

    // Fuzzy app name: a substring is enough (mysql → mysqld).
    let rows = proc_rows(&input, "mysql", "tab", "mysql");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pid.as_str(), "4242");

    // Case-insensitive.
    assert_eq!(proc_rows(&input, "mysql", "tab", "MYSQLD").len(), 1);

    // PID search.
    let rows = proc_rows(&input, "mysql", "tab", "900");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].command.as_str(), "nginx: worker process");

    // Port search (exact daemon port).
    let rows = proc_rows(&input, "mysql", "tab", "3306");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pid.as_str(), "4242");
    assert_eq!(proc_rows(&input, "mysql", "tab", "44").len(), 1); // nginx :443

    // Empty query keeps everything (including whitespace/empty comma terms).
    assert_eq!(proc_rows(&input, "mysql", "tab", "  ").len(), 3);
    assert_eq!(proc_rows(&input, "mysql", "tab", " , ,").len(), 3);

    // Multiple searches are ORed, separated by English commas.
    let rows = proc_rows(&input, "mysql", "tab", "mysql,nginx");
    assert_eq!(rows.len(), 2);
    let rows = proc_rows(&input, "mysql", "tab", " mysql , 443 ");
    assert_eq!(rows.len(), 2);
    // Name + PID can be combined too.
    let rows = proc_rows(&input, "mysql", "tab", "python3,4242");
    assert_eq!(rows.len(), 2);

    // No match yields no rows.
    assert!(proc_rows(&input, "mysql", "tab", "postgres,oracle").is_empty());
}
