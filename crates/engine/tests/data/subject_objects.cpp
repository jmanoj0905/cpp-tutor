// A graph of objects that know their neighbours.
#include <vector>
using namespace std;

struct Node {
    int val;
    vector<Node *> neighbors;
    Node(int v) : val(v) {}
};

int main() {
    Node *a = new Node(1), *b = new Node(2), *c = new Node(3);
    a->neighbors.push_back(b);
    b->neighbors.push_back(a);
    b->neighbors.push_back(c);
    Node *at = b;
    return at->val; // linked
}
