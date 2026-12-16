// A 12-node singly linked list: wider than its shape panel, which scrolls.
struct Node {
    int val;
    Node *next;
};
int main() {
    Node *head = nullptr;
    for (int i = 0; i < 12; i++) {
        head = new Node{i, head};
    }
    int sum = 0;
    for (Node *p = head; p; p = p->next) {
        sum += p->val;
    }
    return sum == 66 ? 0 : 1;
}
