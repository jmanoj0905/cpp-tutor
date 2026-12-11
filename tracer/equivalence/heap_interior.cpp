// Interior, one-past-end and dangling heap pointers keep the same block base
// and element list.
int main() {
  int* a = new int[6]{1, 2, 3, 4, 5, 6};
  int* mid = a + 3;
  int* end = a + 6;
  *mid = 40;
  int* b = new int(9);
  delete b;
  delete[] a;
  int* dangling = a;
  return mid == end ? 1 : 0;
}
