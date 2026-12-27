// Variables that point into arrays, near and far.
#include <string>
#include <vector>
using namespace std;

int search(const vector<int> &nums, int target) {
    int l = 0, r = nums.size() - 1;
    while (l <= r) {
        int mid = l + (r - l) / 2;
        if (nums[mid] == target) return mid; // search
        if (nums[mid] < target) l = mid + 1;
        else r = mid - 1;
    }
    return -1;
}

void sort(int *a, int n) {
    for (int i = 1; i < n; i++)
        for (int j = i; j > 0 && a[j - 1] > a[j]; j--) {
            int t = a[j]; // swap
            a[j] = a[j - 1];
            a[j - 1] = t;
        }
}

int common(string a, string b) {
    vector<vector<int>> dp(a.size() + 1, vector<int>(b.size() + 1, 0));
    for (int i = 1; i <= (int)a.size(); i++)
        for (int j = 1; j <= (int)b.size(); j++) {
            if (a[i - 1] == b[j - 1]) dp[i][j] = dp[i - 1][j - 1] + 1; // match
            else dp[i][j] = max(dp[i - 1][j], dp[i][j - 1]);           // other
        }
    return dp[a.size()][b.size()];
}

struct Pile {
    int items[4];
    int top;
    Pile() : top(0) {}
    void push(int x) {
        int at = top++;
        items[at] = x;
        x = 0; // pushed
    }
};

int main() {
    vector<int> nums = {1, 3, 5, 7, 9};
    int at = search(nums, 7);
    int raw[5] = {9, 4, 2, 7, 1};
    sort(raw + 1, 3);
    int n = common("ab", "cab");
    Pile p;
    p.push(5);
    p.push(6);
    return at + n + raw[0] + p.top;
}
