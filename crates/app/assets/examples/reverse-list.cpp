#include <iostream>
using namespace std;

struct ListNode {
    int val;
    ListNode* next;
    ListNode(int val) : val(val), next(nullptr) {}
};

ListNode* reverse(ListNode* head) {
    ListNode* prev = nullptr;
    ListNode* curr = head;
    while (curr != nullptr) {
        ListNode* next = curr->next;
        curr->next = prev;  // turn the arrow round
        prev = curr;
        curr = next;
    }
    return prev;
}

int main() {
    ListNode* head = new ListNode(1);
    head->next = new ListNode(2);
    head->next->next = new ListNode(3);
    head->next->next->next = new ListNode(4);

    head = reverse(head);

    for (ListNode* node = head; node != nullptr; node = node->next) {
        cout << node->val << " ";
    }
    cout << endl;

    while (head != nullptr) {
        ListNode* next = head->next;
        delete head;
        head = next;
    }
    return 0;
}
