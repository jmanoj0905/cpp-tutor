// A heap in a plain array.
void sink(int *a, int n, int i) {
    int most = i, l = 2 * i + 1, r = 2 * i + 2;
    if (l < n && a[l] > a[most]) most = l;
    if (r < n && a[r] > a[most]) most = r;
    if (most == i) return;
    int t = a[i]; // swap
    a[i] = a[most];
    a[most] = t;
    sink(a, n, most);
}

int main() {
    int nums[] = {3, 9, 4, 1, 7};
    for (int i = 1; i >= 0; i--) sink(nums, 5, i);
    return nums[0]; // heap ready
}
