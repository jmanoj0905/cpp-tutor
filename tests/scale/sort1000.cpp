#include <cstdio>

// Bottom-up merge sort of 1,000 pseudo-random numbers.
unsigned a[1000];
unsigned b[1000];

int main() {
  unsigned x = 12345;
  for (int i = 0; i < 1000; i++) {
    x = x * 1103515245u + 12345u;
    a[i] = (x >> 16) % 10000;
  }
  for (int width = 1; width < 1000; width *= 2) {
    for (int lo = 0; lo < 1000; lo += 2 * width) {
      int mid = lo + width < 1000 ? lo + width : 1000;
      int hi = lo + 2 * width < 1000 ? lo + 2 * width : 1000;
      int i = lo;
      int j = mid;
      for (int k = lo; k < hi; k++) {
        if (i < mid && (j >= hi || a[i] <= a[j])) {
          b[k] = a[i];
          i++;
        } else {
          b[k] = a[j];
          j++;
        }
      }
    }
    for (int i = 0; i < 1000; i++) {
      a[i] = b[i];
    }
  }
  unsigned sum = 0;
  for (int i = 0; i < 1000; i++) {
    sum = sum * 31 + a[i];
  }
  printf("%u %u %u\n", a[0], a[999], sum);
}
