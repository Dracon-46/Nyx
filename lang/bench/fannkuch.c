#include <stdio.h>
static long long fk(long long n){ long long perm1[32],perm[32],count[32];
for(long long i=0;i<n;i++){perm1[i]=i;perm[i]=0;count[i]=0;}
long long maxflips=0,checksum=0,permcount=0,r=n;
for(;;){ while(r!=1){count[r-1]=r;r--;}
 for(long long i=0;i<n;i++)perm[i]=perm1[i];
 long long flips=0,k=perm[0];
 while(k!=0){ long long i=0,j=k; while(i<j){long long t=perm[i];perm[i]=perm[j];perm[j]=t;i++;j--;} flips++; k=perm[0]; }
 if(flips>maxflips)maxflips=flips;
 if(permcount%2==0)checksum+=flips; else checksum-=flips;
 for(;;){ if(r==n){printf("%lld\n",checksum);return maxflips;}
  long long p0=perm1[0]; for(long long i=0;i<r;i++)perm1[i]=perm1[i+1]; perm1[r]=p0;
  count[r]--; if(count[r]>0)break; r++; }
 permcount++; } }
int main(void){ printf("%lld\n",fk(10)); return 0;}
