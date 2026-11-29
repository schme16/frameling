//! The splay tree polygon-clipping sits on (npm splaytree 3.x, Sleator's top-down splay), ported step for step. The
//! comparators have side effects (sweep events link their points as they are compared), so the exact sequence of
//! comparisons matters, not just the ordering: a different tree would link points in a different order.

pub const NIL: usize = usize::MAX;

struct Node<K> {
    key: K,
    left: usize,
    right: usize,
}

/// A comparator: negative, zero or positive, like JS.
pub type Cmp<'a, K> = &'a mut dyn FnMut(K, K) -> i32;

pub struct Tree<K: Copy> {
    // Node 0 is the scratch node the top-down splay hangs its left and right pieces on.
    nodes: Vec<Node<K>>,
    root: usize,
    size: usize,
}

impl<K: Copy> Tree<K> {
    pub fn new(scratch_key: K) -> Self {
        Tree { nodes: vec![Node { key: scratch_key, left: NIL, right: NIL }], root: NIL, size: 0 }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn key(&self, node: usize) -> K {
        self.nodes[node].key
    }

    fn new_node(&mut self, key: K) -> usize {
        self.nodes.push(Node { key, left: NIL, right: NIL });
        self.nodes.len() - 1
    }

    fn splay(&mut self, i: K, mut t: usize, c: Cmp<K>) -> usize {
        let n = 0usize;
        self.nodes[n].left = NIL;
        self.nodes[n].right = NIL;
        let mut l = n;
        let mut r = n;
        loop {
            let cmp = c(i, self.nodes[t].key);
            if cmp < 0 {
                if self.nodes[t].left == NIL {
                    break;
                }
                let tl = self.nodes[t].left;
                if c(i, self.nodes[tl].key) < 0 {
                    // rotate right
                    let y = tl;
                    self.nodes[t].left = self.nodes[y].right;
                    self.nodes[y].right = t;
                    t = y;
                    if self.nodes[t].left == NIL {
                        break;
                    }
                }
                // link right
                self.nodes[r].left = t;
                r = t;
                t = self.nodes[t].left;
            } else if cmp > 0 {
                if self.nodes[t].right == NIL {
                    break;
                }
                let tr = self.nodes[t].right;
                if c(i, self.nodes[tr].key) > 0 {
                    // rotate left
                    let y = tr;
                    self.nodes[t].right = self.nodes[y].left;
                    self.nodes[y].left = t;
                    t = y;
                    if self.nodes[t].right == NIL {
                        break;
                    }
                }
                // link left
                self.nodes[l].right = t;
                l = t;
                t = self.nodes[t].right;
            } else {
                break;
            }
        }
        // assemble
        self.nodes[l].right = self.nodes[t].left;
        self.nodes[r].left = self.nodes[t].right;
        self.nodes[t].left = self.nodes[n].right;
        self.nodes[t].right = self.nodes[n].left;
        t
    }

    /// Inserts a key, allowing duplicates.
    pub fn insert(&mut self, key: K, c: Cmp<K>) {
        self.size += 1;
        let node = self.new_node(key);
        if self.root == NIL {
            self.root = node;
            return;
        }
        let t = self.splay(key, self.root, c);
        let cmp = c(key, self.nodes[t].key);
        if cmp < 0 {
            self.nodes[node].left = self.nodes[t].left;
            self.nodes[node].right = t;
            self.nodes[t].left = NIL;
        } else if cmp >= 0 {
            self.nodes[node].right = self.nodes[t].right;
            self.nodes[node].left = t;
            self.nodes[t].right = NIL;
        }
        self.root = node;
    }

    /// Adds a key if it is not already there. Returns the node holding it (the new root).
    pub fn add(&mut self, key: K, c: Cmp<K>) -> usize {
        let node = self.new_node(key);
        if self.root == NIL {
            self.size += 1;
            self.root = node;
        }
        let t = self.splay(key, self.root, c);
        let cmp = c(key, self.nodes[t].key);
        if cmp == 0 {
            self.root = t;
        } else {
            if cmp < 0 {
                self.nodes[node].left = self.nodes[t].left;
                self.nodes[node].right = t;
                self.nodes[t].left = NIL;
            } else if cmp > 0 {
                self.nodes[node].right = self.nodes[t].right;
                self.nodes[node].left = t;
                self.nodes[t].right = NIL;
            }
            self.size += 1;
            self.root = node;
        }
        self.root
    }

    pub fn remove(&mut self, key: K, c: Cmp<K>) {
        self.root = self.remove_from(key, self.root, c);
    }

    fn remove_from(&mut self, i: K, t: usize, c: Cmp<K>) -> usize {
        if t == NIL {
            return NIL;
        }
        let t = self.splay(i, t, c);
        let cmp = c(i, self.nodes[t].key);
        if cmp == 0 {
            let x;
            if self.nodes[t].left == NIL {
                x = self.nodes[t].right;
            } else {
                let tl = self.nodes[t].left;
                x = self.splay(i, tl, c);
                self.nodes[x].right = self.nodes[t].right;
            }
            self.size -= 1;
            return x;
        }
        t
    }

    /// Removes and returns the smallest key.
    pub fn pop(&mut self, c: Cmp<K>) -> Option<K> {
        if self.root == NIL {
            return None;
        }
        let mut t = self.root;
        while self.nodes[t].left != NIL {
            t = self.nodes[t].left;
        }
        let key = self.nodes[t].key;
        self.root = self.splay(key, self.root, c);
        self.root = self.remove_from(key, self.root, c);
        Some(key)
    }

    /// Finds a key (splaying it to the root). None when it is not there.
    pub fn find(&mut self, key: K, c: Cmp<K>) -> Option<usize> {
        if self.root != NIL {
            self.root = self.splay(key, self.root, c);
            if c(key, self.nodes[self.root].key) != 0 {
                return None;
            }
        }
        if self.root == NIL { None } else { Some(self.root) }
    }

    /// The node after `d`, or None.
    pub fn next(&self, d: usize, c: Cmp<K>) -> Option<usize> {
        let mut root = self.root;
        let mut successor = NIL;
        if self.nodes[d].right != NIL {
            let mut s = self.nodes[d].right;
            while self.nodes[s].left != NIL {
                s = self.nodes[s].left;
            }
            return Some(s);
        }
        while root != NIL {
            let cmp = c(self.nodes[d].key, self.nodes[root].key);
            if cmp == 0 {
                break;
            } else if cmp < 0 {
                successor = root;
                root = self.nodes[root].left;
            } else {
                root = self.nodes[root].right;
            }
        }
        if successor == NIL { None } else { Some(successor) }
    }

    /// The node before `d`, or None.
    pub fn prev(&self, d: usize, c: Cmp<K>) -> Option<usize> {
        let mut root = self.root;
        let mut predecessor = NIL;
        if self.nodes[d].left != NIL {
            let mut p = self.nodes[d].left;
            while self.nodes[p].right != NIL {
                p = self.nodes[p].right;
            }
            return Some(p);
        }
        while root != NIL {
            let cmp = c(self.nodes[d].key, self.nodes[root].key);
            if cmp == 0 {
                break;
            } else if cmp < 0 {
                root = self.nodes[root].left;
            } else {
                predecessor = root;
                root = self.nodes[root].right;
            }
        }
        if predecessor == NIL { None } else { Some(predecessor) }
    }
}
