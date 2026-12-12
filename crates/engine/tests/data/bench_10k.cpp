// Synthetic budget program (Task 12): about 2,000 visible steps over a
// 10,000-element vector<int> plus an array of 500 structs, so every step
// past the setup shows over 10k values. The fill runs in libstdc++ headers
// (std::iota), whose instructions don't count as user-code steps.
#include <numeric>
#include <vector>

struct Point {
    int x;
    int y;
};

int main() {
    std::vector<int> v(10000);
    std::iota(v.begin(), v.end(), 0);
    Point pts[500] = {};
    long sum = 0;
    for (int i = 0; i < 640; i++) {
        sum += v[(i * 13) % 10000];
        pts[i % 500].x += i;
    }
    return sum > 0 ? 0 : 1;
}
