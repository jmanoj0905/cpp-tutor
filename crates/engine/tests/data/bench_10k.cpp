// Synthetic budget program (Task 12): a 10,000-element vector<int> and 500
// structs (filled in libstdc++ headers, which don't count as user steps),
// then a loop that runs into MAX_STEPS: the recording is cut there and never
// returns, leaving about 2,000 visible steps that each show over 10k values.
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
