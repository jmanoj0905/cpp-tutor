// Core decoder fixture (Task 8): scalars, chars, enums, structs, unions,
// arrays, and pointers to the stack, globals, a string literal and the
// heap, plus dangling, garbage and uninitialised pointers.
#include <cstdint>

enum Color { Red, Green = 5, Blue };
struct Pt { int x; int y; };
struct Tagged : Pt { char tag; };
union Bits { unsigned u; float f; };
int grid[2][3] = {{1, 2, 3}, {4, 5, 6}};
const char* lit = "hey";

int main() {
  char c = 'x';
  char nul = 0;
  bool flag = true;
  short neg = -2;
  unsigned long long big = 18446744073709551615ULL;
  double half = 0.5;
  Color col = Blue;
  Tagged t;
  t.x = 1;
  t.y = 2;
  t.tag = 'q';
  Bits b;
  b.u = 1;
  Pt* pts = new Pt[2]{{1, 2}, {3, 4}};
  Pt* second = pts + 1;
  void* bytes = new char[3]{7, 8, 9};
  int* gone = new int(2);
  delete gone;
  int* garbage = (int*)(uintptr_t)0x12345678;
  int* wild;
  int** pw = &wild;  // keeps `wild` in memory without reading it
  int* row = grid[1];
  int* local = &t.y;
  int sum = c + nul + flag + neg + (int)big + (int)half + col + t.tag + (int)b.u;
  sum += second->x + *row + *local + (gone != nullptr) + (garbage != nullptr) + (bytes != nullptr) + (pw != nullptr);
  return sum > 0 ? 0 : 1;
}
