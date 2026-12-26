#include <iostream>
#include <vector>
using namespace std;

// Returns where target is in the sorted nums, or -1.
int search(const vector<int>& nums, int target) {
    int left = 0;
    int right = nums.size() - 1;
    while (left <= right) {
        int mid = left + (right - left) / 2;
        if (nums[mid] == target) {
            return mid;
        }
        if (nums[mid] < target) {
            left = mid + 1;
        } else {
            right = mid - 1;
        }
    }
    return -1;
}

int main() {
    vector<int> nums = {2, 5, 8, 12, 16, 23, 38, 56};
    cout << "23 is at index " << search(nums, 23) << endl;
    cout << "7 is at index " << search(nums, 7) << endl;
    return 0;
}
