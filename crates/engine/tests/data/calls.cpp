// Calls and returns with nothing but plain numbers in sight, for a model
// that keeps the callers' frames. Addresses hide in a number, so that a
// callee can change its callers without a pointer on screen. Only `put`, at
// the end, has one.
enum Mode { Idle, Busy };
struct Mix {
  int count;
  char tag;
  double share;
  unsigned low : 3;
  unsigned high : 5;
};

unsigned long where;
int total;
int grid[2][3];

int sum(int n) {
  if (n == 0) return 0;
  int rest = sum(n - 1);
  return rest + n;
}

// Every frame shows the same static numbers.
int remember(int n) {
  static int seen[5];
  seen[n] = n * n;
  if (n == 0) return seen[0];
  int below = remember(n - 1);
  return below + seen[n];
}

int poke(int depth) {
  if (depth == 0) {
    *(int *)where = 77;
    total++;
    *(int *)where += 1;
    grid[1][2] = total;
    return 1;
  }
  int own = depth;
  own += poke(depth - 1);
  return own;
}

int target() {
  int hit = 1;
  int list[3] = {4, 5, 6};
  where = (unsigned long)&hit;
  int got = poke(3);
  where = (unsigned long)&list[1];
  got += poke(2);
  return hit + list[1] + got;
}

// Bytes of a caller that are more than a number.
int retag(int depth) {
  if (depth == 0) {
    *(char *)where = 'z';
    *(char *)where = 'q';
    return 0;
  }
  int own = retag(depth - 1);
  return own + 1;
}

int shapes() {
  char letter = 'a';
  Mode mode = Idle;
  Mix mix = {1, 'm', 0.5, 2, 3};
  int unset;
  where = (unsigned long)&letter;
  int n = retag(2);
  mode = Busy;
  where = (unsigned long)&mix.tag;
  n += retag(2);
  mix.high = 9;
  mix.share = 1.0 / 3;
  unset = n;
  return unset + letter + mode;
}

int leaf(int x) { return x + 1; }

int helper(int x) {
  int twice = x * 2;
  return twice;
}

// One stack, other variables: the call sites differ.
int sites() {
  int r = leaf(1);
  r += helper(r);
  {
    int inner = 5;
    r += leaf(inner);
    r += helper(inner);
  }
  {
    double other = 2.5;
    r += helper(r);
    other += r;
  }
  return r + leaf(r);
}

int loop() {
  int sums[3] = {0, 0, 0};
  for (int i = 0; i < 6; i++) {
    sums[i % 3] += helper(i);
    sums[i % 3] += leaf(i);
  }
  return sums[0] + sums[1] + sums[2];
}

int block(int depth) {
  if (depth == 0) {
    where = (unsigned long)new int[2];
    *(int *)where = 3;
    int read = *(int *)where;
    delete[] (int *)where;
    return read;
  }
  int own = block(depth - 1);
  return own + 1;
}

int nest(int n) {
  int own[3] = {n, n + 1, n + 2};
  if (n < 70) own[1] = nest(n + 1);
  own[2] = own[0];
  return own[1];
}

int wide(int n) {
  int cells[300];
  cells[0] = n;
  if (n > 0) cells[1] = wide(n - 1);
  cells[2] = cells[0];
  return cells[2];
}

void put(int *to, int n) {
  if (n > 0) return put(to, n - 1);
  *to = 7;
}

int main() {
  int all = sum(4);
  all += remember(4);
  all += target();
  all += shapes();
  all += sites();
  all += loop();
  all += block(2);
  all += nest(0);
  all += wide(5);
  all += sum(2);
  put(&all, 2);
  all += sum(1);
  return all > 0 ? 0 : 1;
}
