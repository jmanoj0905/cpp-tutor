// Recorded on an amd64 computer, for what differs there: tests/amd64.rs.
#include <cstdlib>
#include <string>
#include <vector>
using namespace std;

int calls = 0;
int cmp(const void* a, const void* b) { calls++; return *(const int*)a - *(const int*)b; }

int largest(const vector<int>& v) {
    if (v.empty()) {
        return -1;
    }
    vector<int> copy(v.size(), 7);
    int big[64];
    big[0] = copy[0];
    for (int x : v) big[0] = max(big[0], x);
    return big[0];
}

int main() {
    string word = "abc";
    char letter = 'x';
    char low = -56;
    string accent = "\xc3\xa9";
    int a[6] = {5, 2, 6, 1, 4, 3};
    qsort(a, 6, sizeof(int), cmp);
    return largest({3, 1, 2}) + calls;
}
