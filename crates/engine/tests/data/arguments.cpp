#include <map>
#include <string>
#include <vector>
using namespace std;

struct Node {
  int val;
  Node *next;
};
struct Point {
  int x, y;
};
struct Graph {
  vector<int> edges;
  int size;
};

int pay(vector<int> &coins, int amount, map<int, int> &dp) {
  if (amount <= 0)
    return 0;
  return pay(coins, amount - 2, dp);
}
int length(Node *head) { return head ? 1 + length(head->next) : 0; }
void put(vector<vector<char>> board, vector<string> &out, string &row, int col) {}
int scalars(char c, double d, bool b, const int &n, long l, unsigned char u) { return n; }
int objects(Point p, Graph &g, int a[], const char *s, Point *q) { return p.x; }
int lists(vector<int> v, vector<double> w, string s, vector<int> none) { return 0; }

int main() {
  vector<int> coins = {1, 2, 5};
  map<int, int> dp;
  pay(coins, 3, dp);
  Node b = {20, nullptr}, a = {10, &b};
  length(&a);
  vector<vector<char>> board;
  vector<string> out;
  string row = "a \"rather\" long piece of text";
  put(board, out, row, 4);
  int n = 7;
  scalars('x', 2.5, true, n, -3, 200);
  Graph g = {{1}, 1};
  Point p = {3, 4};
  objects(p, g, &n, "hi", &p);
  lists({1, 2, 3, 4, 5, 6}, {0.5}, "hi", {});
}
