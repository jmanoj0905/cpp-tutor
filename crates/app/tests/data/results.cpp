#include <vector>

int total = 0;

bool is_even(int n) {
    return n % 2 == 0;
}

void add(int n, bool twice) {
    total += twice ? 2 * n : n;
}

double average(int sum, int count) {
    return (double)sum / count;
}

int* biggest(std::vector<int>& v) {
    int* best = nullptr;
    for (int& x : v) {
        if (!best || x > *best) best = &x;
    }
    return best;
}

int main() {
    std::vector<int> v = {3, 8, 5};
    for (int x : v) {
        add(x, is_even(x));
    }
    double mean = average(total, 3);
    return *biggest(v) > mean ? 0 : 1;
}
