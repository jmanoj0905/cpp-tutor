// Lists that point more than one way, and lists that are turned around.
#include <cstddef>

struct Both {
    int val;
    Both *next;
    Both *prev;
    Both *spare; // never points anywhere
    Both(int v) : val(v), next(NULL), prev(NULL), spare(NULL) {}
};
struct Level {
    int val;
    Level *next;
    Level *child;
    Level(int v) : val(v), next(NULL), child(NULL) {}
};
struct Way {
    int val;
    Way *next;
    Way *prev;
    Way *child;
    Way(int v) : val(v), next(NULL), prev(NULL), child(NULL) {}
};
struct Item {
    int val;
    Item *next;
    Item(int v, Item *n) : val(v), next(n) {}
};
struct Tree {
    int val;
    Tree *left;
    Tree *right;
    Tree(int v) : val(v), left(NULL), right(NULL) {}
};

struct Letter {
    bool end;
    Letter *kids[26];
    Letter() : end(false), kids() {}
};

Both *turn(Both *head) {
    Both *last = NULL;
    for (Both *at = head; at != NULL; at = at->prev) {
        last = at->prev;
        at->prev = at->next;
        at->next = last; // both turned
    }
    return last->prev;
}

Item *reverse(Item *head) {
    Item *done = NULL;
    while (head != NULL) {
        Item *rest = head->next;
        head->next = done;
        done = head;
        head = rest; // item turned
    }
    return done;
}

int main() {
    Both *a = new Both(1);
    for (int v = 4; v > 1; v--) {
        Both *n = new Both(v);
        n->prev = a;
        n->next = a->next;
        if (a->next) a->next->prev = n;
        a->next = n;
    }
    a = turn(a); // both ready

    Level *top = new Level(1);
    top->next = new Level(2);
    top->next->next = new Level(3);
    top->child = new Level(4);
    top->child->child = new Level(5);
    top->next->child = new Level(6);
    int level = 0; // levels ready

    Way *w = new Way(1);
    w->next = new Way(2);
    w->next->prev = w;
    w->child = new Way(3);
    level++; // ways ready

    Item *list = NULL;
    for (int v = 4; v > 0; v--) list = new Item(v, list);
    list = reverse(list); // list ready
    level++; // list turned

    // A thread from a tree's predecessor back up looks like a pair of links.
    Tree *t = new Tree(2);
    t->left = new Tree(1);
    t->left->right = t;
    t->left->right = NULL;
    level++; // tree ready

    Letter *words = new Letter();
    words->kids['b' - 'a'] = new Letter();
    words->kids['b' - 'a']->kids['e' - 'a'] = new Letter();
    words->kids['b' - 'a']->kids['e' - 'a']->end = true;
    level++; // word ready
    return level;
}
