#include <deque>
#include <string>
#include <vector>
using namespace std;

int main() {
  vector<string> words(100, "ab");
  vector<string> longs(100, "a string longer than fifteen");
  deque<int> dq;
  for (int i = 0; i < 2000; i++) dq.push_back(i);
  return (int)(words.size() + longs.size() + dq.size());
}
