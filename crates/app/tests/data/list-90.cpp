// A 90-node singly linked list: taller than its shape panel even in rows, so it
// scrolls.
struct Node {
    int val;
    Node *next;
};
int main() {
    Node *head = nullptr;
    for (int i = 0; i < 90; i++) {
        head = new Node{i, head};
    }
    int sum = 0;
    for (Node *p = head; p; p = p->next) {
        sum += p->val;
    }
    return sum == 4005 ? 0 : 1;
}
