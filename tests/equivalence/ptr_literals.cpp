// Pointers to string literals and global char arrays: the literal expands to
// its characters, the global array stays a global.
char gbuf[8] = "abc";
int garr[3] = {1, 2, 3};

int main() {
  const char* s = "hello";
  char* p = gbuf;
  int* q = garr + 1;
  const char* t = s + 2;
  p[0] = 'x';
  *q = 7;
  return t[0] == 'l' ? 0 : 1;
}
