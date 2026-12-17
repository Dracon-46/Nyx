#include <stdio.h>
int main(void){ long long n=1600,total=0;
for(long long y=0;y<n;y++){ double ci=2.0*(double)y/(double)n-1.0;
 for(long long x=0;x<n;x++){ double cr=2.0*(double)x/(double)n-1.5, zr=0,zi=0; long long k=0;
  while(k<50 && zr*zr+zi*zi<=4.0){ double t=zr*zr-zi*zi+cr; zi=2.0*zr*zi+ci; zr=t; k++; }
  if(k==50) total++; } }
printf("%lld\n",total); return 0;}
