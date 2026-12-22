struct Node {
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
}

fn make_tree(depth: i32) -> Box<Node> {
    if depth > 0 {
        Box::new(Node {
            left: Some(make_tree(depth - 1)),
            right: Some(make_tree(depth - 1)),
        })
    } else {
        Box::new(Node {
            left: None,
            right: None,
        })
    }
}

fn check_tree(n: &Node) -> i64 {
    match (&n.left, &n.right) {
        (Some(l), Some(r)) => 1 + check_tree(l) + check_tree(r),
        _ => 1,
    }
}

fn main() {
    let min_depth = 4;
    let max_depth = 18;
    let stretch_depth = max_depth + 1;
    let mut total: i64 = 0;

    let stretch = make_tree(stretch_depth);
    let stretch_check = check_tree(&stretch);
    drop(stretch);
    total += stretch_check;
    println!("stretch={}", stretch_check);

    let long_lived = make_tree(max_depth);

    let mut depth = min_depth;
    while depth <= max_depth {
        let iterations = 1 << (max_depth - depth + min_depth);
        let mut check: i64 = 0;
        for _ in 0..iterations {
            let t = make_tree(depth);
            check += check_tree(&t);
        }
        total += check;
        println!("d={} iter={} check={}", depth, iterations, check);
        depth += 2;
    }

    let ll_check = check_tree(&long_lived);
    drop(long_lived);
    total += ll_check;
    println!("long_lived={}", ll_check);
    println!("total={}", total);
}
